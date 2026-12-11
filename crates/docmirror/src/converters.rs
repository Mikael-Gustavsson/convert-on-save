//! Konverterare: gränssnittet mellan pipelinen och de tjänster som gör själva
//! konverteringen (Docling native och VLM i `clients::docling`).
//!
//! En konverterare implementerar [`Converter`] och returnerar ett
//! [`ConvertedDocument`]. [`ConverterRegistry`] väljer konverterare per väg. Fel som
//! bara gäller en fil ska returneras som `Err` (pipelinen skriver då ett `failed`-
//! dokument och fortsätter) eller som ett dokument med status `failed`.
//!
//! Traitmetoden returnerar en boxad future ([`BoxFuture`]) i stället för `async fn`, så
//! att konverterare kan lagras som `Arc<dyn Converter>` utan crate:n `async-trait`.
//! En implementation skriver `Box::pin(async move { … })`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

use thiserror::Error;

use crate::config::{Config, DoclingBackend, VlmModel};
use crate::model::{
    Block, ConvertedDocument, Counts, DocStatus, ImageBlock, ImageData, Location, Route,
};

/// En boxad, `Send`-bar future (för traits med asynkrona metoder).
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Fel från en konverterare. Gäller bara den aktuella filen.
#[derive(Debug, Error)]
pub enum ConvertError {
    /// Konverteringen misslyckades; texten blir `status_reason`.
    #[error("{0}")]
    Failed(String),
    /// Tjänsten kunde inte nås (anslutningsfel, tidsgräns, 5xx efter omförsök):
    /// dokumentet blir `failed` och försöks igen nästa körning (granskningsfix 5).
    #[error("{0}")]
    Unavailable(String),
    /// Källfilen kunde inte läsas.
    #[error("cannot read source file: {0}")]
    Io(#[from] std::io::Error),
}

/// En källfil som ska konverteras.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    /// Absolut sökväg i containern (under `/src`).
    pub abs_path: PathBuf,
    /// Sökväg relativt `SRC`, exakt som på disk, med `/`.
    pub source_path: String,
    /// Filtyp från `router`, t.ex. `pdf`.
    pub filetype: String,
    /// Storlek i byte.
    pub size: u64,
    /// Ändringstid.
    pub mtime: SystemTime,
}

impl SourceFile {
    /// Filnamnet (sista komponenten i `source_path`).
    pub fn file_name(&self) -> &str {
        self.source_path
            .rsplit('/')
            .next()
            .unwrap_or(&self.source_path)
    }
}

/// Inställningar för en konvertering.
#[derive(Debug, Clone, PartialEq)]
pub struct ConvertOptions {
    /// Väg som routern valt (en konverterare kan använda den som ledning).
    pub route: Route,
    /// Docling-backend.
    pub backend: DoclingBackend,
    /// VLM-vägen är påslagen.
    pub vlm_enabled: bool,
    /// Granite Docling-modell.
    pub model: VlmModel,
    /// OCR-motor, t.ex. `tesseract`.
    pub ocr_engine: String,
    /// OCR-språk, t.ex. `swe`.
    pub ocr_lang: String,
    /// Begär OCR av text i bilder.
    pub picture_ocr: bool,
    /// Begär bildklassificering.
    pub picture_classification: bool,
    /// Antal sidor enligt ett tidigare pass (native-resultatet före omroutning till VLM),
    /// om det är känt. VLM-vägen i Docling använder det för att konvertera sida för sida
    /// och sätta sidmarkörer själv (WP10, se `clients::docling`).
    pub page_count_hint: Option<u32>,
}

impl ConvertOptions {
    /// Inställningar ur konfigurationen för en given väg.
    pub fn from_config(config: &Config, route: Route) -> Self {
        Self {
            route,
            backend: config.docling.backend,
            vlm_enabled: config.vlm.enabled,
            model: config.vlm.model,
            ocr_engine: config.docling.ocr_engine.clone(),
            ocr_lang: config.docling.ocr_lang.clone(),
            picture_ocr: config.docling.picture_ocr,
            picture_classification: config.docling.picture_classification,
            page_count_hint: None,
        }
    }
}

/// En konverterare.
pub trait Converter: Send + Sync {
    /// Kort namn för loggar.
    fn name(&self) -> &str;

    /// Om konverteraren faktiskt konverterar (en riktig tjänst). `false` för
    /// [`UnsupportedConverter`]. Används av omkonverteringsregeln i `pipeline`: ett
    /// dokument som blev `unsupported` utan att en riktig konverterare försökt
    /// konverteras om när dess väg får en tillgänglig konverterare.
    fn available(&self) -> bool {
        true
    }

    /// Kontroll före första konverteringen (t.ex. att tjänsten svarar). Ett fel
    /// avbryter körningen innan något konverteras, med meddelandet som orsak.
    fn preflight(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    /// Konverterar en källfil.
    fn convert<'a>(
        &'a self,
        file: &'a SourceFile,
        opts: &'a ConvertOptions,
    ) -> BoxFuture<'a, Result<ConvertedDocument, ConvertError>>;
}

/// Konverterare per väg.
#[derive(Clone)]
pub struct ConverterRegistry {
    /// Native-vägen (Docling).
    pub native: Arc<dyn Converter>,
    /// VLM-vägen (Docling + Granite Docling).
    pub vlm: Arc<dyn Converter>,
    /// Format som inte stöds.
    pub unsupported: Arc<dyn Converter>,
}

impl ConverterRegistry {
    /// Samma konverterare för native och VLM, [`UnsupportedConverter`] för resten.
    pub fn single(converter: Arc<dyn Converter>) -> Self {
        Self {
            native: converter.clone(),
            vlm: converter,
            unsupported: Arc::new(UnsupportedConverter::new()),
        }
    }

    /// Konverteraren för en väg.
    pub fn get(&self, route: Route) -> &Arc<dyn Converter> {
        match route {
            Route::Native => &self.native,
            Route::Vlm => &self.vlm,
            Route::Unsupported => &self.unsupported,
        }
    }
}

impl std::fmt::Debug for ConverterRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConverterRegistry")
            .field("native", &self.native.name())
            .field("vlm", &self.vlm.name())
            .field("unsupported", &self.unsupported.name())
            .finish()
    }
}

/// Ger alltid ett `unsupported`-dokument. Med [`UnsupportedConverter::with_reason`]
/// används en fast orsak (t.ex. som platshållare innan en riktig klient finns);
/// annars routerns orsak för filtypen.
#[derive(Debug, Clone, Default)]
pub struct UnsupportedConverter {
    reason: Option<String>,
}

impl UnsupportedConverter {
    /// Använder routerns orsak per filtyp.
    pub fn new() -> Self {
        Self::default()
    }

    /// Fast orsak för alla filer.
    pub fn with_reason(reason: impl Into<String>) -> Self {
        Self {
            reason: Some(reason.into()),
        }
    }
}

impl Converter for UnsupportedConverter {
    fn name(&self) -> &str {
        "unsupported"
    }

    fn available(&self) -> bool {
        false
    }

    fn convert<'a>(
        &'a self,
        file: &'a SourceFile,
        _opts: &'a ConvertOptions,
    ) -> BoxFuture<'a, Result<ConvertedDocument, ConvertError>> {
        Box::pin(async move {
            let reason = self.reason.clone().unwrap_or_else(|| {
                crate::router::route_for(&file.source_path, b"")
                    .reason
                    .unwrap_or_else(|| {
                        format!(
                            "filformatet {} stöds inte av docmirror",
                            file.filetype.to_uppercase()
                        )
                    })
            });
            Ok(ConvertedDocument::unsupported(&file.filetype, reason))
        })
    }
}

/// Testkonverterare utan nätverk. Används av pipelinetesterna och senare WP:s.
///
/// Beteende per filtyp:
/// - text (`md`, `csv`, `txt`, `html`): en rubrik med filnamnet och ett stycke per
///   icke-tom rad i filen;
/// - bilder (`png`, `jpeg`, `tiff`, `bmp`, `webp`, `gif`): ett bildblock med filens
///   egna byte (som en fristående bild) och bildtexten `Bildtext <filnamn>`;
/// - övriga (`pdf`, `docx`, …): `page=1`-markör för `pdf`, `slide=1` för `pptx`,
///   `sheet="Blad1"` för `xlsx`, en rubrik och ett stycke med filnamnet;
/// - en PDF vars namn innehåller `skann` simulerar en skannad sida: på native-vägen
///   ges ingen text (så att `router::refine_route` föreslår VLM), på VLM-vägen text;
/// - extra bilder per källsökväg via [`MockConverter::with_image`];
/// - källsökvägar i [`MockConverter::fail_on`] ger `Err`;
/// - med [`MockConverter::set_vlm_unavailable`] ger VLM-vägen
///   [`ConvertError::Unavailable`] (tjänsten nås inte).
///
/// Räknar anropen ([`MockConverter::calls`]).
#[derive(Debug, Default)]
pub struct MockConverter {
    fail: HashSet<String>,
    extra_images: HashMap<String, Vec<ImageData>>,
    calls: AtomicUsize,
    converted: std::sync::Mutex<Vec<String>>,
    vlm_unavailable: std::sync::atomic::AtomicBool,
}

impl MockConverter {
    /// En ny mock.
    pub fn new() -> Self {
        Self::default()
    }

    /// Låter konverteringen av `source_path` misslyckas.
    pub fn fail_on(mut self, source_path: &str) -> Self {
        self.fail.insert(source_path.to_owned());
        self
    }

    /// Lägger till en inbäddad bild i dokumentet för `source_path`.
    pub fn with_image(mut self, source_path: &str, bytes: Vec<u8>) -> Self {
        self.extra_images
            .entry(source_path.to_owned())
            .or_default()
            .push(ImageData {
                bytes,
                mime: "image/png".to_owned(),
            });
        self
    }

    /// Låter VLM-vägen svara som om tjänsten inte gick att nå (eller inte, med `false`).
    pub fn set_vlm_unavailable(&self, down: bool) {
        self.vlm_unavailable.store(down, Ordering::SeqCst);
    }

    /// Antal anrop till `convert`.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// Källsökvägar som konverterats, i anropsordning.
    pub fn converted(&self) -> Vec<String> {
        self.converted.lock().map(|v| v.clone()).unwrap_or_default()
    }

    /// Nollställer räknaren och listan.
    pub fn reset(&self) {
        self.calls.store(0, Ordering::SeqCst);
        if let Ok(mut v) = self.converted.lock() {
            v.clear();
        }
    }
}

impl Converter for MockConverter {
    fn name(&self) -> &str {
        "mock"
    }

    fn convert<'a>(
        &'a self,
        file: &'a SourceFile,
        opts: &'a ConvertOptions,
    ) -> BoxFuture<'a, Result<ConvertedDocument, ConvertError>> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if let Ok(mut v) = self.converted.lock() {
                v.push(file.source_path.clone());
            }
            if opts.route == Route::Vlm && self.vlm_unavailable.load(Ordering::SeqCst) {
                return Err(ConvertError::Unavailable(
                    "granite-vlm kunde inte nås (mock)".to_owned(),
                ));
            }
            if self.fail.contains(&file.source_path) {
                return Err(ConvertError::Failed(format!(
                    "mock-fel för {}",
                    file.source_path
                )));
            }
            let name = file.file_name().to_owned();
            let mut blocks = Vec::new();
            let mut counts = Counts::default();
            match file.filetype.as_str() {
                "md" | "csv" | "txt" | "html" => {
                    let text = std::fs::read(&file.abs_path)?;
                    let text = String::from_utf8_lossy(&text);
                    blocks.push(Block::Heading {
                        level: 1,
                        text: name.clone(),
                    });
                    blocks.extend(
                        text.lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .map(|l| Block::Paragraph(l.to_owned())),
                    );
                }
                "png" | "jpeg" | "tiff" | "bmp" | "webp" | "gif" => {
                    counts.pages = Some(1);
                    blocks.push(Block::Image(ImageBlock {
                        data: ImageData {
                            bytes: std::fs::read(&file.abs_path)?,
                            mime: format!("image/{}", file.filetype),
                        },
                        caption: None,
                        text: Some(format!("Bildtext {name}")),
                        classification: None,
                    }));
                }
                other => {
                    match other {
                        "pdf" => {
                            counts.pages = Some(1);
                            blocks.push(Block::Loc(Location::Page(1)));
                        }
                        "pptx" => {
                            counts.slides = Some(1);
                            blocks.push(Block::Loc(Location::Slide(1)));
                        }
                        "xlsx" => {
                            counts.sheets = Some(1);
                            blocks.push(Block::Loc(Location::Sheet("Blad1".to_owned())));
                        }
                        _ => {}
                    }
                    let scanned = other == "pdf" && name.contains("skann");
                    if !scanned || opts.route == Route::Vlm {
                        blocks.push(Block::Heading {
                            level: 1,
                            text: name.clone(),
                        });
                        blocks.push(Block::Paragraph(format!("Mockinnehåll i {name}.")));
                    }
                }
            }
            for data in self
                .extra_images
                .get(&file.source_path)
                .into_iter()
                .flatten()
            {
                blocks.push(Block::Image(ImageBlock {
                    data: data.clone(),
                    caption: Some(format!("Figur i {name}")),
                    text: Some(format!("Text i bild från {name}")),
                    classification: None,
                }));
            }
            Ok(ConvertedDocument {
                filetype: file.filetype.clone(),
                route: opts.route,
                backend: "mock".to_owned(),
                status: DocStatus::Ok,
                status_reason: None,
                counts,
                title: Some(name),
                blocks,
                versions: BTreeMap::from([("mock".to_owned(), "1".to_owned())]),
                ocr_pages: Vec::new(),
            })
        })
    }
}
