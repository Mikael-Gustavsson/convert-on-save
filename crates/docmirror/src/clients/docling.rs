//! Adapter mot Docling (FR-08).
//!
//! Kapslar skillnaderna mellan `docling-rs-serve` (backend `rs`, native-routen
//! `POST /v1/convert`) och Python-`docling-serve` (backend `py`, `POST /v1/convert/file`)
//! så att resten av koden ser en och samma modell av DoclingDocument ([`schema`]), som
//! [`mapper`] gör om till block i mellanmodellen.
//!
//! **Anrop (`rs`):** multipart-delen `file` med ett ASCII-namn som behåller ändelsen
//! (`input.pdf`; Docling väljer format på ändelsen), samt `to=json`, `images=embedded`,
//! `do_picture_classification`, `do_picture_ocr`, `ocr_engine`, `ocr_lang`,
//! `document_timeout` och på VLM-vägen `pipeline=vlm` + `vlm_model` (repo-id:t för
//! `--model`). VLM-endpointen är låst på serversidan i `compose.yaml`
//! (`DOCLING_RS_VLM_ENDPOINT`); `vlm_model` per anrop kräver inte `--allow-url-fetch`
//! (det gör bara `vlm_endpoint`). Före första VLM-anropet kontrollerar [`VlmCheck`]
//! att `granite-vlm` serverar just den modellen.
//!
//! **Anrop (`py`):** multipart-delen `files`, `to_formats=json`,
//! `image_export_mode=embedded`, `do_ocr=true`, `ocr_engine`, `ocr_lang`,
//! `do_picture_classification`, `document_timeout` och `pipeline=vlm` (serverns
//! standardpreset `DOCLING_SERVE_DEFAULT_VLM_PRESET` väljer modell). Svaret är
//! `{"document":{"json_content":…},"status":…,"errors":[…]}`.
//!
//! **Fel:** 415/422 från `rs` (okänt format) och `status: skipped` från `py` blir
//! [`DoclingError::Unsupported`] (dokumentet får status `unsupported` med orsak). Övriga
//! 4xx/5xx och `status: failure` blir [`DoclingError::Failed`] (status `failed`, försöks
//! igen nästa körning). Anslutningsfel och 429/502/503/504 försöks om med backoff
//! ([`crate::clients::http`]). `X-Docling-Status: partial_success` (rs) och
//! `status: partial_success` (py) ger status `partial`.
//!
//! **Fristående bilder** (PNG, JPEG, TIFF, BMP, WebP, GIF): Docling ger bara OCR-text i
//! `texts[]`. Dokumentet blir ett enda bildblock med **källfilens egna byte** (beslut:
//! fristående bilder behåller sitt format) och all text som bildtext; texten upprepas
//! inte som stycken. **Flersidig TIFF:** Docling konverterar bara första sidan, så
//! `docmirror` delar upp filen själv ([`crate::images::multipage`]), skickar varje sida
//! som PNG och skriver `page=`-markör + ett bildblock (PNG för sidan) per sida.
//!
//! **Sidmarkörer på VLM-vägen (WP10):** riktig Granite-utdata (`<location value="N"/>`)
//! ger tom `prov` i docling-rs 2.100.1, så sidan för en text går inte att läsa ur svaret.
//! En PDF på VLM-vägen (`rs`) konverteras därför sida för sida med `pages=N-N` när
//! sidantalet är känt (`ConvertOptions::page_count_hint`, från native-passet), och
//! `docmirror` sätter `page=N` själv. Utan känt sidantal görs ett anrop; saknar svaret
//! lägen och har flera sidor görs det om sida för sida, och en sida får `page=1`.

pub mod mapper;
pub mod schema;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::multipart::{Form, Part};
use thiserror::Error;

use self::mapper::MapOptions;
use self::schema::{ConvertDocumentResponse, DoclingDocument, ErrorBody};
use crate::clients::gate::ModelGate;
use crate::clients::http::{BodyError, HttpError, HttpService, read_body_limited};
use crate::clients::openai::{self, ModelCheckError};
use crate::config::{Config, DoclingBackend, VlmModel};
use crate::converters::{BoxFuture, ConvertError, ConvertOptions, Converter, SourceFile};
use crate::model::{
    Block, ConvertedDocument, Counts, DocStatus, ImageBlock, ImageData, Location, Route,
};

/// Fel från Docling.
#[derive(Debug, Error)]
pub enum DoclingError {
    /// Formatet stöds inte av Docling (permanent).
    #[error("unsupported by Docling: {0}")]
    Unsupported(String),
    /// Konverteringen misslyckades.
    #[error("{0}")]
    Failed(String),
    /// Tjänsten svarade 502/503/504 även efter omförsöken (transportfel,
    /// granskningsfix 5).
    #[error("{0}")]
    Unavailable(String),
    /// Tjänsten kunde inte nås eller svarade inte i tid.
    #[error(transparent)]
    Http(#[from] HttpError),
}

/// En konverteringsbegäran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertRequest {
    /// Filens byte.
    pub bytes: bytes::Bytes,
    /// Ändelse utan punkt (bestämmer formatet i Docling), t.ex. `pdf`.
    pub extension: String,
    /// VLM-vägen (`pipeline=vlm`).
    pub vlm: bool,
    /// Granite-modellen (`vlm_model`, repo-id:t) på VLM-vägen.
    pub vlm_model: Option<String>,
    /// OCR-motor.
    pub ocr_engine: String,
    /// OCR-språk.
    pub ocr_lang: String,
    /// Bild-OCR.
    pub picture_ocr: bool,
    /// Bildklassificering.
    pub picture_classification: bool,
    /// Sidintervall `(första, sista)`, 1-baserat och inklusive (`pages=A-B`, bara `rs`).
    /// Används på VLM-vägen för att konvertera sida för sida (WP10).
    pub pages: Option<(u32, u32)>,
}

impl ConvertRequest {
    /// Begäran för en fil med inställningar ur [`ConvertOptions`].
    pub fn new(bytes: impl Into<bytes::Bytes>, extension: &str, opts: &ConvertOptions) -> Self {
        Self {
            bytes: bytes.into(),
            extension: extension.to_owned(),
            vlm: opts.route == Route::Vlm,
            vlm_model: (opts.route == Route::Vlm).then(|| opts.model.repo_id().to_owned()),
            ocr_engine: opts.ocr_engine.clone(),
            ocr_lang: opts.ocr_lang.clone(),
            picture_ocr: opts.picture_ocr,
            picture_classification: opts.picture_classification,
            pages: None,
        }
    }

    /// Filnamnet som skickas: `input.<ändelse>` (ASCII, behåller formatet).
    pub fn file_name(&self) -> String {
        let ext: String = self
            .extension
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        if ext.is_empty() {
            "input".to_owned()
        } else {
            format!("input.{ext}")
        }
    }
}

/// Ett lyckat svar.
#[derive(Debug, Clone)]
pub struct DoclingResponse {
    /// Dokumentet.
    pub document: DoclingDocument,
    /// Orsak när Docling bara gav ett delresultat.
    pub partial: Option<String>,
}

/// Klient mot Docling (`rs` eller `py`).
#[derive(Debug, Clone)]
pub struct DoclingClient {
    http: HttpService,
    backend: DoclingBackend,
    base_url: String,
    document_timeout_secs: u64,
    max_response_bytes: u64,
}

fn yes_no(b: bool) -> &'static str {
    if b { "true" } else { "false" }
}

impl DoclingClient {
    /// Klient ur konfigurationen (`[docling]`, `[http]`).
    pub fn from_config(config: &Config) -> Result<Self, HttpError> {
        let http = HttpService::new(
            "docling",
            &config.http,
            Duration::from_secs(config.docling.timeout_secs),
            config.docling.max_concurrency,
        )?;
        Ok(Self::new(
            http,
            config.docling.backend,
            &config.docling.url,
            config.docling.document_timeout_secs,
        )
        .with_max_response_bytes(config.docling.max_response_bytes))
    }

    /// Klient med given HTTP-tjänst.
    pub fn new(
        http: HttpService,
        backend: DoclingBackend,
        base_url: &str,
        document_timeout_secs: u64,
    ) -> Self {
        Self {
            http,
            backend,
            base_url: base_url.trim_end_matches('/').to_owned(),
            document_timeout_secs,
            max_response_bytes: crate::config::DoclingConfig::default().max_response_bytes,
        }
    }

    /// Största tillåtna svar i byte (`docling.max_response_bytes`).
    pub fn with_max_response_bytes(mut self, limit: u64) -> Self {
        self.max_response_bytes = limit;
        self
    }

    /// Backend.
    pub fn backend(&self) -> DoclingBackend {
        self.backend
    }

    /// `rs` eller `py`.
    pub fn backend_name(&self) -> &'static str {
        match self.backend {
            DoclingBackend::Rs => "rs",
            DoclingBackend::Py => "py",
        }
    }

    /// Kontrollerar att Docling svarar och är redo (`GET /ready` för `rs`,
    /// `GET /health` för `py`). Anslutningsfel och 503 (uppvärmning) försöks om enligt
    /// `[http]`.
    pub async fn ready(&self) -> Result<(), DoclingError> {
        let path = match self.backend {
            DoclingBackend::Rs => "/ready",
            DoclingBackend::Py => "/health",
        };
        let url = format!("{}{path}", self.base_url);
        let resp = self
            .http
            .send(&url, |c| c.get(&url).timeout(Duration::from_secs(10)))
            .await?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(DoclingError::Failed(format!(
                "Docling at {} is not ready: HTTP {}",
                self.base_url,
                resp.status().as_u16()
            )))
        }
    }

    /// Konverterar en fil till DoclingDocument.
    pub async fn convert(&self, req: &ConvertRequest) -> Result<DoclingResponse, DoclingError> {
        match self.backend {
            DoclingBackend::Rs => self.convert_rs(req).await,
            DoclingBackend::Py => self.convert_py(req).await,
        }
    }

    /// Fildelen. `Bytes` delas mellan omförsöken (en klon är en referensräkning, ingen
    /// kopia av filen, granskningsfix 14).
    fn file_part(req: &ConvertRequest) -> Part {
        let part = || {
            Part::stream_with_length(
                reqwest::Body::from(req.bytes.clone()),
                req.bytes.len() as u64,
            )
            .file_name(req.file_name())
        };
        match part().mime_str("application/octet-stream") {
            Ok(p) => p,
            Err(_) => part(),
        }
    }

    /// Läser svaret med gränsen `docling.max_response_bytes`.
    async fn read_body(&self, resp: reqwest::Response) -> Result<bytes::Bytes, DoclingError> {
        match read_body_limited("docling", resp, self.max_response_bytes).await {
            Ok(b) => Ok(b),
            Err(BodyError::Http(e)) => Err(DoclingError::Http(e)),
            Err(BodyError::TooLarge { limit }) => Err(DoclingError::Failed(format!(
                "Doclings svar är större än docling.max_response_bytes ({limit} byte)"
            ))),
        }
    }

    async fn convert_rs(&self, req: &ConvertRequest) -> Result<DoclingResponse, DoclingError> {
        let url = format!("{}/v1/convert", self.base_url);
        let timeout = self.document_timeout_secs.to_string();
        let resp = self
            .http
            .send(&url, |c| {
                let mut form = Form::new()
                    .part("file", Self::file_part(req))
                    .text("to", "json")
                    .text("images", "embedded")
                    .text(
                        "do_picture_classification",
                        yes_no(req.picture_classification),
                    )
                    .text("do_picture_ocr", yes_no(req.picture_ocr))
                    .text("ocr_engine", req.ocr_engine.clone())
                    .text("ocr_lang", req.ocr_lang.clone())
                    .text("document_timeout", timeout.clone());
                if let Some((first, last)) = req.pages {
                    form = form.text("pages", format!("{first}-{last}"));
                }
                if req.vlm {
                    form = form.text("pipeline", "vlm");
                    if let Some(model) = &req.vlm_model {
                        form = form.text("vlm_model", model.clone());
                    }
                }
                c.post(&url).multipart(form)
            })
            .await?;
        let status = resp.status();
        let header = |name: &str| {
            resp.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        };
        let partial = header("x-docling-status")
            .filter(|s| s.eq_ignore_ascii_case("partial_success"))
            .map(|_| {
                header("x-docling-errors")
                    .unwrap_or_else(|| "Docling gav bara ett delresultat".to_owned())
            });
        let body = self.read_body(resp).await?;
        if !status.is_success() {
            return Err(error_for_status(status, &body, DoclingBackend::Rs));
        }
        let value: serde_json::Value = serde_json::from_slice(&body)
            .map_err(|e| DoclingError::Failed(format!("Docling returned invalid JSON: {e}")))?;
        let document = if let Some(results) = value.get("results").and_then(|r| r.as_array()) {
            // Batchsvar (t.ex. ett arkiv): ett dokument per fil, vilket inte går att
            // spegla som en .md per källfil.
            return Err(DoclingError::Unsupported(format!(
                "Docling svarade med {} dokument (arkiv eller batch); arkiv stöds inte",
                results.len()
            )));
        } else {
            serde_json::from_value::<DoclingDocument>(value).map_err(|e| {
                DoclingError::Failed(format!("Docling returned an unexpected document: {e}"))
            })?
        };
        Ok(DoclingResponse { document, partial })
    }

    async fn convert_py(&self, req: &ConvertRequest) -> Result<DoclingResponse, DoclingError> {
        let url = format!("{}/v1/convert/file", self.base_url);
        let timeout = self.document_timeout_secs.to_string();
        let resp = self
            .http
            .send(&url, |c| {
                let mut form = Form::new()
                    .part("files", Self::file_part(req))
                    .text("to_formats", "json")
                    .text("image_export_mode", "embedded")
                    .text("do_ocr", "true")
                    .text("ocr_engine", req.ocr_engine.clone())
                    .text("ocr_lang", req.ocr_lang.clone())
                    .text(
                        "do_picture_classification",
                        yes_no(req.picture_classification),
                    )
                    .text("document_timeout", timeout.clone());
                if req.vlm {
                    form = form.text("pipeline", "vlm");
                }
                c.post(&url).multipart(form)
            })
            .await?;
        let status = resp.status();
        let body = self.read_body(resp).await?;
        if !status.is_success() {
            return Err(error_for_status(status, &body, DoclingBackend::Py));
        }
        parse_py_response(&body)
    }
}

/// Tolkar svaret från `POST /v1/convert/file` (Python-`docling-serve` och compat-routen).
pub fn parse_py_response(body: &[u8]) -> Result<DoclingResponse, DoclingError> {
    let resp: ConvertDocumentResponse = serde_json::from_slice(body)
        .map_err(|e| DoclingError::Failed(format!("Docling returned invalid JSON: {e}")))?;
    let errors = resp
        .errors
        .iter()
        .map(|e| e.error_message.trim())
        .filter(|e| !e.is_empty())
        .collect::<Vec<_>>()
        .join("; ");
    match resp.status.as_str() {
        "failure" => {
            return Err(DoclingError::Failed(if errors.is_empty() {
                "Docling could not convert the document".to_owned()
            } else {
                errors
            }));
        }
        "skipped" => {
            return Err(DoclingError::Unsupported(if errors.is_empty() {
                "Docling hoppade över dokumentet".to_owned()
            } else {
                errors
            }));
        }
        _ => {}
    }
    let partial = (resp.status == "partial_success").then(|| {
        if errors.is_empty() {
            "Docling gav bara ett delresultat".to_owned()
        } else {
            errors.clone()
        }
    });
    let document = resp
        .document
        .and_then(|d| d.json_content)
        .ok_or_else(|| DoclingError::Failed("Docling returned no json_content".to_owned()))?;
    Ok(DoclingResponse { document, partial })
}

/// Felet för ett svar som inte är 2xx.
pub fn error_for_status(status: StatusCode, body: &[u8], backend: DoclingBackend) -> DoclingError {
    let message = serde_json::from_slice::<ErrorBody>(body)
        .ok()
        .map(|e| e.message())
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| {
            String::from_utf8_lossy(body)
                .chars()
                .take(500)
                .collect::<String>()
                .trim()
                .to_owned()
        });
    let code = status.as_u16();
    let unsupported = match backend {
        DoclingBackend::Rs => matches!(code, 415 | 422),
        // FastAPI använder 422 för valideringsfel i optionerna, inte för okänt format.
        DoclingBackend::Py => code == 415,
    };
    if unsupported {
        DoclingError::Unsupported(message)
    } else if matches!(code, 502..=504) {
        // Tjänsten är nere eller överbelastad även efter HTTP-lagrets omförsök.
        DoclingError::Unavailable(format!("Docling svarade HTTP {code}: {message}"))
    } else {
        DoclingError::Failed(format!("Docling svarade HTTP {code}: {message}"))
    }
}

/// Filtyper som är fristående rasterbilder.
pub const RASTER_TYPES: &[&str] = &["png", "jpeg", "tiff", "bmp", "webp", "gif"];

/// Ändelsen som skickas till Docling för en filtyp.
pub fn extension_for(filetype: &str) -> &str {
    match filetype {
        "jpeg" => "jpg",
        other => other,
    }
}

/// Kontroll av `granite-vlm` före VLM-vägen: `GET {vlm.url}/models` ska lista
/// repo-id:t för `vlm.model` (`--model`), annars avbryts körningen innan något skrivs.
#[derive(Debug, Clone)]
pub struct VlmCheck {
    http: HttpService,
    url: String,
    model: VlmModel,
}

impl VlmCheck {
    /// Kontroll ur konfigurationen (`vlm.url`, `vlm.model`, `[http]`).
    pub fn from_config(config: &Config) -> Result<Self, HttpError> {
        let http = HttpService::new("granite-vlm", &config.http, Duration::from_secs(10), 1)?
            .with_bearer(config.vlm.api_key.clone());
        Ok(Self::new(http, &config.vlm.url, config.vlm.model))
    }

    /// Kontroll med given HTTP-tjänst.
    pub fn new(http: HttpService, url: &str, model: VlmModel) -> Self {
        Self {
            http,
            url: url.to_owned(),
            model,
        }
    }

    /// Kör kontrollen.
    pub async fn run(&self) -> Result<(), ModelCheckError> {
        let hint = format!(
            " (--model {m}). Run docmirror with the --model that matches GRANITE_MODEL, or restart granite-vlm and docling with GRANITE_MODEL={m}",
            m = self.model.as_str()
        );
        openai::check_served_model(&self.http, &self.url, self.model.repo_id(), &hint).await
    }
}

/// Konverterare som använder Docling, för native- eller VLM-vägen.
#[derive(Debug, Clone)]
pub struct DoclingConverter {
    client: Arc<DoclingClient>,
    name: String,
    map: MapOptions,
    vlm_check: Option<VlmCheck>,
    gate: Option<Arc<ModelGate>>,
}

impl DoclingConverter {
    /// En konverterare för `route` (`Native` eller `Vlm`; vägen styr `pipeline=vlm`
    /// tillsammans med [`ConvertOptions::route`]).
    pub fn new(client: Arc<DoclingClient>, route: Route, map: MapOptions) -> Self {
        let name = format!(
            "docling-{}{}",
            client.backend_name(),
            if route == Route::Vlm { "-vlm" } else { "" }
        );
        Self {
            client,
            name,
            map,
            vlm_check: None,
            gate: None,
        }
    }

    /// Lägger till kontrollen av `granite-vlm` i [`Converter::preflight`] (VLM-vägen).
    pub fn with_vlm_check(mut self, check: VlmCheck) -> Self {
        self.vlm_check = Some(check);
        self
    }

    /// Väcker `granite-vlm` före varje anrop på VLM-vägen och håller den vaken under
    /// anropet ([`ModelGate`], WP11.2).
    pub fn with_gate(mut self, gate: Option<Arc<ModelGate>>) -> Self {
        self.gate = gate;
        self
    }

    /// Versioner: DoclingDocument-schemat och, på VLM-vägen, Granite-modellen med
    /// låst revision (`vlm_model`, `vlm_model_revision`).
    fn versions(&self, doc: &DoclingDocument, opts: &ConvertOptions) -> BTreeMap<String, String> {
        let mut v = BTreeMap::new();
        if !doc.version.is_empty() {
            v.insert("docling_document".to_owned(), doc.version.clone());
        }
        if opts.route == Route::Vlm {
            v.insert("vlm_model".to_owned(), opts.model.repo_id().to_owned());
            v.insert(
                "vlm_model_revision".to_owned(),
                opts.model.revision().to_owned(),
            );
        }
        v
    }

    async fn convert_document(
        &self,
        file: &SourceFile,
        opts: &ConvertOptions,
        bytes: Vec<u8>,
    ) -> Result<ConvertedDocument, ConvertError> {
        let bytes = bytes::Bytes::from(bytes);
        let per_page = self.vlm_page_by_page(file, opts);
        if per_page && let Some(pages) = opts.page_count_hint.filter(|n| *n > 1) {
            return self.convert_vlm_pages(file, opts, bytes, pages).await;
        }
        let req = ConvertRequest::new(bytes.clone(), extension_for(&file.filetype), opts);
        let resp = match self.client.convert(&req).await {
            Ok(r) => r,
            Err(DoclingError::Unsupported(msg)) => {
                return Ok(self.unsupported(file, &msg));
            }
            Err(e @ (DoclingError::Http(_) | DoclingError::Unavailable(_))) => {
                return Err(ConvertError::Unavailable(failure_reason(&e)));
            }
            Err(e) => return Err(ConvertError::Failed(failure_reason(&e))),
        };
        let mut mapped = mapper::map_document(&resp.document, &file.filetype, &self.map);
        if per_page && !mapped.blocks.iter().any(|b| matches!(b, Block::Loc(_))) {
            // Ingen sidproveniens i VLM-svaret (riktig Granite, docling-rs 2.100.1).
            match mapped.counts.pages {
                Some(n) if n > 1 => return self.convert_vlm_pages(file, opts, bytes, n).await,
                _ if !mapped.blocks.is_empty() => {
                    mapped.blocks.insert(0, Block::Loc(Location::Page(1)));
                }
                _ => {}
            }
        }
        Ok(ConvertedDocument {
            filetype: file.filetype.clone(),
            route: opts.route,
            backend: self.client.backend_name().to_owned(),
            status: if resp.partial.is_some() {
                DocStatus::Partial
            } else {
                DocStatus::Ok
            },
            status_reason: resp.partial,
            counts: mapped.counts,
            title: mapped.title,
            blocks: mapped.blocks,
            versions: self.versions(&resp.document, opts),
            ocr_pages: mapped.ocr_pages,
        })
    }

    /// Om VLM-vägen ska sätta sidmarkörer själv: PDF på VLM-vägen med backend `rs`
    /// (`pages=A-B`; WP10). docling-rs 2.100.1 ger tom `prov` för riktig Granite-utdata
    /// (`<location value="N"/>`), så sidan går inte att läsa ur svaret.
    fn vlm_page_by_page(&self, file: &SourceFile, opts: &ConvertOptions) -> bool {
        opts.route == Route::Vlm
            && self.client.backend() == DoclingBackend::Rs
            && file.filetype == "pdf"
    }

    /// VLM-vägen sida för sida (WP10): ett anrop per sida med `pages=N-N`, samtidigt upp
    /// till `docling.max_concurrency`, och `page=N` före varje sidas block. Lägen i
    /// svaren används inte (de saknas eller gäller hela anropet).
    ///
    /// Fel: ett transportfel på någon sida ger `Unavailable` för hela dokumentet (det
    /// försöks igen nästa körning). Misslyckas alla sidor av andra skäl blir resultatet
    /// som för ett enda anrop (`unsupported` eller `failed`); misslyckas några blir
    /// dokumentet `partial` med sidorna i orsaken.
    async fn convert_vlm_pages(
        &self,
        file: &SourceFile,
        opts: &ConvertOptions,
        bytes: bytes::Bytes,
        pages: u32,
    ) -> Result<ConvertedDocument, ConvertError> {
        tracing::debug!(
            source_path = file.source_path,
            pages,
            "VLM route: converting page by page"
        );
        let mut tasks = tokio::task::JoinSet::new();
        for page in 1..=pages {
            let client = self.client.clone();
            let mut req = ConvertRequest::new(bytes.clone(), extension_for(&file.filetype), opts);
            req.pages = Some((page, page));
            tasks.spawn(async move { (page, client.convert(&req).await) });
        }
        let mut results = Vec::with_capacity(pages as usize);
        while let Some(joined) = tasks.join_next().await {
            results.push(
                joined
                    .map_err(|e| ConvertError::Failed(format!("internt fel i VLM-anrop: {e}")))?,
            );
        }
        results.sort_by_key(|(page, _)| *page);

        let mut doc = ConvertedDocument::empty(&file.filetype, opts.route, DocStatus::Ok, None);
        doc.backend = self.client.backend_name().to_owned();
        doc.counts = Counts {
            pages: Some(pages),
            ..Counts::default()
        };
        let mut problems: Vec<String> = Vec::new();
        let mut unsupported: Option<String> = None;
        let mut unsupported_pages = 0u32;
        let mut converted = 0u32;
        for (page, result) in results {
            let resp = match result {
                Ok(resp) => resp,
                Err(e @ (DoclingError::Http(_) | DoclingError::Unavailable(_))) => {
                    return Err(ConvertError::Unavailable(format!(
                        "sida {page}: {}",
                        failure_reason(&e)
                    )));
                }
                Err(DoclingError::Unsupported(msg)) => {
                    problems.push(format!("sida {page}: {msg}"));
                    unsupported.get_or_insert(msg);
                    unsupported_pages += 1;
                    continue;
                }
                Err(e) => {
                    problems.push(format!("sida {page}: {}", failure_reason(&e)));
                    continue;
                }
            };
            converted += 1;
            if let Some(why) = resp.partial {
                problems.push(format!("sida {page}: {why}"));
            }
            if doc.versions.is_empty() {
                doc.versions = self.versions(&resp.document, opts);
            }
            let mapped = mapper::map_document(&resp.document, &file.filetype, &self.map);
            if doc.title.is_none() {
                doc.title = mapped.title;
            }
            let mut blocks = mapped
                .blocks
                .into_iter()
                .filter(|b| !matches!(b, Block::Loc(_)))
                .peekable();
            if blocks.peek().is_some() {
                doc.blocks.push(Block::Loc(Location::Page(page)));
                doc.blocks.extend(blocks);
            }
        }
        if converted == 0 {
            if unsupported_pages == pages
                && let Some(msg) = unsupported
            {
                return Ok(self.unsupported(file, &msg));
            }
            return Err(ConvertError::Failed(problems.join("; ")));
        }
        if !problems.is_empty() {
            doc.status = DocStatus::Partial;
            doc.status_reason = Some(format!(
                "VLM-vägen gav inte alla sidor: {}",
                problems.join("; ")
            ));
        }
        Ok(doc)
    }

    fn unsupported(&self, file: &SourceFile, msg: &str) -> ConvertedDocument {
        let mut d = ConvertedDocument::unsupported(
            &file.filetype,
            format!("Docling kan inte läsa filen ({msg})"),
        );
        // Backenden sätts så att omkonverteringsregeln vet att en riktig konverterare
        // redan har försökt (se `pipeline`).
        d.backend = self.client.backend_name().to_owned();
        d
    }

    /// Text och klass för en bild (en sida). Kunde Docling inte läsa bilden står
    /// orsaken i `problem`; anslutningsfel ger `Err` (dokumentet blir `failed` och
    /// försöks igen nästa körning).
    async fn image_text(
        &self,
        bytes: bytes::Bytes,
        extension: &str,
        opts: &ConvertOptions,
    ) -> Result<PageText, ConvertError> {
        let req = ConvertRequest::new(bytes, extension, opts);
        match self.client.convert(&req).await {
            Ok(resp) => Ok(PageText {
                text: Some(mapper::all_text(&resp.document, &self.map)).filter(|t| !t.is_empty()),
                class: mapper::first_classification(&resp.document),
                problem: resp.partial,
            }),
            Err(e @ (DoclingError::Http(_) | DoclingError::Unavailable(_))) => {
                Err(ConvertError::Unavailable(failure_reason(&e)))
            }
            Err(e) => Ok(PageText {
                text: None,
                class: None,
                problem: Some(e.to_string()),
            }),
        }
    }

    async fn convert_image(
        &self,
        file: &SourceFile,
        opts: &ConvertOptions,
        bytes: Vec<u8>,
    ) -> Result<ConvertedDocument, ConvertError> {
        let mut doc = ConvertedDocument::empty(&file.filetype, opts.route, DocStatus::Ok, None);
        doc.backend = self.client.backend_name().to_owned();
        let mut problems = Vec::new();
        // Delas med begäran utan kopia; tillbaka till Vec utan kopia när begäran är klar.
        let bytes = bytes::Bytes::from(bytes);

        let pages = if file.filetype == "tiff" {
            // Avkodning och PNG-kodning är CPU-tungt: egen tråd (granskningsfix 14).
            let tiff = bytes.clone();
            let split =
                tokio::task::spawn_blocking(move || crate::images::multipage::split_tiff(&tiff))
                    .await
                    .map_err(|e| {
                        ConvertError::Failed(format!("internt fel vid TIFF-uppdelning: {e}"))
                    })?;
            match split {
                Ok(p) if p.len() > 1 => Some(p),
                Ok(_) => None,
                Err(e) => {
                    tracing::warn!(source_path = file.source_path, error = %e, "cannot split TIFF; converting it whole");
                    None
                }
            }
        } else {
            None
        };

        match pages {
            Some(pages) => {
                doc.counts = Counts {
                    pages: Some(u32::try_from(pages.len()).unwrap_or(u32::MAX)),
                    ..Counts::default()
                };
                for (n, png) in pages.into_iter().enumerate() {
                    let page = u32::try_from(n + 1).unwrap_or(u32::MAX);
                    let png = bytes::Bytes::from(png);
                    let PageText {
                        text,
                        class,
                        problem,
                    } = self.image_text(png.clone(), "png", opts).await?;
                    problems.extend(problem.map(|p| format!("sida {page}: {p}")));
                    doc.blocks.push(Block::Loc(Location::Page(page)));
                    doc.blocks.push(Block::Image(ImageBlock {
                        data: ImageData {
                            bytes: Vec::from(png),
                            mime: "image/png".to_owned(),
                        },
                        caption: None,
                        text,
                        classification: class,
                    }));
                }
            }
            None => {
                let PageText {
                    text,
                    class,
                    problem,
                } = self
                    .image_text(bytes.clone(), extension_for(&file.filetype), opts)
                    .await?;
                problems.extend(problem);
                doc.blocks.push(Block::Image(ImageBlock {
                    data: ImageData {
                        bytes: Vec::from(bytes),
                        mime: format!("image/{}", file.filetype),
                    },
                    caption: None,
                    text,
                    classification: class,
                }));
            }
        }
        if !problems.is_empty() {
            doc.status = DocStatus::Partial;
            doc.status_reason = Some(format!(
                "texten i bilden kunde inte läsas: {}",
                problems.join("; ")
            ));
        }
        Ok(doc)
    }
}

/// Text i en bild (sida).
struct PageText {
    text: Option<String>,
    class: Option<crate::model::Classification>,
    problem: Option<String>,
}

/// Orsak (svenska) för ett misslyckat anrop.
fn failure_reason(e: &DoclingError) -> String {
    match e {
        DoclingError::Http(h) => format!("Docling kunde inte nås: {h}"),
        DoclingError::Unavailable(m) => format!("Docling är inte tillgänglig: {m}"),
        other => other.to_string(),
    }
}

impl Converter for DoclingConverter {
    fn name(&self) -> &str {
        &self.name
    }

    fn preflight(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            self.client.ready().await.map_err(|e| {
                format!(
                    "Docling ({}) is not reachable or not ready: {e}. Start it first, e.g. `docker compose --profile cpu up -d docling`.",
                    self.client.backend_name()
                )
            })?;
            if let Some(check) = &self.vlm_check {
                check
                    .run()
                    .await
                    .map_err(|e| format!("VLM model check failed: {e}"))?;
            }
            Ok(())
        })
    }

    fn convert<'a>(
        &'a self,
        file: &'a SourceFile,
        opts: &'a ConvertOptions,
    ) -> BoxFuture<'a, Result<ConvertedDocument, ConvertError>> {
        Box::pin(async move {
            // Docling anropar granite-vlm direkt: den hålls vaken under hela anropet.
            let _awake = match (&self.gate, opts.route) {
                (Some(gate), Route::Vlm) => Some(gate.ensure_ready().await.map_err(|e| {
                    ConvertError::Unavailable(format!("granite-vlm kunde inte väckas: {e}"))
                })?),
                _ => None,
            };
            let path = file.abs_path.clone();
            let bytes = tokio::task::spawn_blocking(move || std::fs::read(path))
                .await
                .map_err(|e| ConvertError::Failed(format!("internt fel vid läsning: {e}")))??;
            if RASTER_TYPES.contains(&file.filetype.as_str()) {
                self.convert_image(file, opts, bytes).await
            } else {
                self.convert_document(file, opts, bytes).await
            }
        })
    }
}

#[cfg(test)]
mod tests;
