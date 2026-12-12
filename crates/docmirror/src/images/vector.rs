//! Vektorisering av diagram med Unlimited-SVG (FR-09, FR-10, FR-16): [`SvgProcessor`]
//! ligger framför [`RasterProcessor`].
//!
//! Flöde per bild:
//!
//! 1. Format och tröskel ([`probe`]): okänt format → `failed`, under `min_side_px` →
//!    överhoppad.
//! 2. Klassificering ([`classify`]): Doclings klass, annars heuristik på pixlarna.
//!    `photo` (och allt när SVG är avstängd) → originalraster med `kind` satt.
//! 3. `diagram`: deduplicering på `(image_sha256, svg_params)`. En lyckad SVG
//!    återanvänds; ett tidigare misslyckande med samma `svg_params`
//!    (`vector_failed`-raster) försöks inte igen. `--force-svg` hoppar över båda (men
//!    inte det som redan genererats under samma körning).
//! 4. Förbehandling ([`preprocess`]) och anrop till `svg-worker` ([`SvgClient`]) med
//!    `svg.temperature`; underkänns svaret (extraktion, XML, `<svg>`-rot, storlek, se
//!    [`crate::svg_validate`]) görs **ett** omförsök med `svg.retry_temperature`.
//! 5. Lyckat: `<metadata>` (asset-id + `docmirror`-version) läggs in och SVG:n skrivs
//!    atomiskt till `_assets/<xx>/<id>.svg`. Id:t för ett befintligt vektorasset för
//!    samma bild behålls (vid `--force-svg` och ändrade `svg_params`).
//! 6. Misslyckat: originalrastret (`mode: raster`, `status: vector_failed`, dokumentet
//!    `partial`). Ett ogiltigt modellsvar sparar `svg_params` i posten (samma
//!    parametrar försöks inte igen), även i ett befintligt raster för samma bild
//!    (granskningsfix 10); fel i anropet (tjänsten nås inte, tidsgräns, 5xx efter
//!    omförsök) gör det inte, utan sätter [`ProcessedImage::needs_retry`], så att
//!    dokumentet konverteras om nästa körning (granskningsfix 5).
//!
//! Samma bild (SHA-256) behandlas av en uppgift i taget (lås per bild), så att två
//! dokument med samma diagram inte båda anropar `svg-worker`.
//!
//! **`svg_params`** ([`svg_params`]): de första 16 hextecknen av SHA-256 över modell,
//! repo, revision, temperatur, omförsökstemperatur, `max_tokens`, `max_svg_bytes`,
//! prompt och [`preprocess::PREPROCESS_VERSION`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use image::DynamicImage;

use super::classify::{self, Source};
use super::preprocess::{self, Prepared};
use super::{
    AssetLookup, ImageContext, ImageError, ImageProcessor, ImageStatus, ProcessedImage, RasterMeta,
    RasterProcessor, probe,
};
use crate::clients::gate::ModelGate;
use crate::clients::svg::{PROMPT, SvgClient, SvgClientError};
use crate::config::{ClassificationConfig, Config, SvgConfig};
use crate::converters::BoxFuture;
use crate::fsio;
use crate::index::{AssetKind, AssetMode, AssetRecord, AssetStatus, Id};
use crate::model::ImageData;
use crate::svg_validate;

/// Hash av de inställningar som påverkar SVG-resultatet.
pub fn svg_params(svg: &SvgConfig) -> String {
    let canonical = format!(
        "v1;model={};repo={};revision={};temperature={:?};retry_temperature={:?};max_tokens={};max_svg_bytes={};prompt={};preprocess={}",
        svg.model,
        svg.model_repo,
        svg.model_revision,
        svg.temperature,
        svg.retry_temperature,
        svg.max_tokens,
        svg.max_svg_bytes,
        PROMPT,
        preprocess::PREPROCESS_VERSION,
    );
    fsio::sha256_hex(canonical.as_bytes())[..16].to_owned()
}

/// Varför vektoriseringen misslyckades.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Failure {
    /// Modellen gav ingen giltig SVG (efter omförsöket). Försöks inte igen med samma
    /// `svg_params`.
    Invalid(String),
    /// Anropet misslyckades (nätverk, tidsgräns, 5xx). Försöks igen nästa körning.
    Transport(String),
}

/// SVG-processorn.
pub struct SvgProcessor {
    client: Option<SvgClient>,
    svg: SvgConfig,
    classification: ClassificationConfig,
    params: String,
    raster: RasterProcessor,
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    gate: Option<Arc<ModelGate>>,
}

impl std::fmt::Debug for SvgProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SvgProcessor")
            .field("svg_enabled", &self.client.is_some())
            .field("svg_params", &self.params)
            .finish()
    }
}

impl SvgProcessor {
    /// Ur konfigurationen: klient mot `svg-worker` bara när `svg.enabled`.
    pub fn from_config(config: &Config) -> Result<Self, crate::clients::http::HttpError> {
        let client = if config.svg.enabled {
            Some(SvgClient::from_config(config)?)
        } else {
            None
        };
        Ok(Self::new(config, client))
    }

    /// Med given klient (`None` = bara klassificering och raster).
    pub fn new(config: &Config, client: Option<SvgClient>) -> Self {
        Self {
            client,
            svg: config.svg.clone(),
            classification: config.images.classification.clone(),
            params: svg_params(&config.svg),
            raster: RasterProcessor,
            locks: Mutex::new(HashMap::new()),
            gate: None,
        }
    }

    /// Väcker `svg-worker` före varje vektorisering och håller den vaken under anropet
    /// ([`ModelGate`], WP11.2).
    pub fn with_gate(mut self, gate: Option<Arc<ModelGate>>) -> Self {
        self.gate = gate;
        self
    }

    /// `svg_params` för den här konfigurationen.
    pub fn params(&self) -> &str {
        &self.params
    }

    fn lock_for(&self, sha: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut map = self.locks.lock().unwrap_or_else(|e| e.into_inner());
        map.entry(sha.to_owned()).or_default().clone()
    }

    fn raster_meta(&self, kind: AssetKind) -> RasterMeta {
        RasterMeta {
            kind,
            ..RasterMeta::default()
        }
    }

    /// Ett eller två anrop till `svg-worker`: den validerade SVG:n och temperaturen.
    async fn generate(
        &self,
        client: &SvgClient,
        prepared: &Prepared,
    ) -> Result<(String, f64), Failure> {
        let mut last = Failure::Invalid("inget försök gjordes".to_owned());
        for (attempt, temperature) in [self.svg.temperature, self.svg.retry_temperature]
            .into_iter()
            .enumerate()
        {
            match client
                .complete(&prepared.data_url, temperature, self.svg.max_tokens)
                .await
            {
                Ok(raw) => match svg_validate::extract_and_validate(&raw, self.svg.max_svg_bytes) {
                    Ok(svg) => return Ok((svg, temperature)),
                    Err(e) => {
                        tracing::warn!(attempt = attempt + 1, temperature, error = %e, "svg-worker returned no valid SVG");
                        last = Failure::Invalid(e.to_string());
                    }
                },
                Err(SvgClientError::Status { status, message }) if (400..500).contains(&status) => {
                    // Ett 4xx (t.ex. för lång kontext) blir detsamma igen.
                    return Err(Failure::Invalid(format!("HTTP {status}: {message}")));
                }
                Err(e @ SvgClientError::TooLarge { .. }) => {
                    // Ett för stort svar är ett ogiltigt modellsvar, inget transportfel.
                    tracing::warn!(attempt = attempt + 1, temperature, error = %e, "svg-worker response too large");
                    last = Failure::Invalid(e.to_string());
                }
                Err(e) => return Err(Failure::Transport(e.to_string())),
            }
        }
        Err(last)
    }

    async fn process_inner(
        &self,
        img: &ImageData,
        ctx: &ImageContext<'_>,
    ) -> Result<ProcessedImage, ImageError> {
        if let Err(outcome) = probe(img, ctx) {
            return Ok(*outcome);
        }
        // Klassificering: Doclings klass, annars avkodning (CPU-tungt, egen tråd).
        let mut decoded: Option<DynamicImage> = None;
        let kind = match ctx
            .classification
            .and_then(|c| classify::docling_kind(c, &self.classification))
        {
            Some(kind) => {
                tracing::debug!(source_path = ctx.source_path, ?kind, class = ?ctx.classification, "image classified by docling");
                kind
            }
            None => {
                let bytes = img.bytes.clone();
                let cfg = self.classification.clone();
                let (kind, source, img_out) = tokio::task::spawn_blocking(move || {
                    let img = preprocess::decode_oriented(&bytes).ok();
                    let (kind, source) = classify::classify(None, || img.clone(), &cfg);
                    (kind, source, img)
                })
                .await
                .unwrap_or((AssetKind::Photo, Source::Undecodable, None));
                if source == Source::Undecodable {
                    tracing::info!(
                        source_path = ctx.source_path,
                        "image cannot be decoded; treated as photo"
                    );
                }
                decoded = img_out;
                kind
            }
        };
        let client = match &self.client {
            Some(c) if kind == AssetKind::Diagram && !ctx.no_svg => c,
            _ => return self.raster.store(img, ctx, &self.raster_meta(kind)),
        };

        let sha = fsio::sha256_hex(&img.bytes);
        let lock = self.lock_for(&sha);
        let _guard = lock.lock().await;
        let assets: &dyn AssetLookup = ctx.assets;
        let honour = |id: &Id| !ctx.force_svg || assets.is_new(id);

        // Deduplicering.
        let mut keep_id: Option<Id> = None;
        if let Some(existing) = assets.find_vector(&sha, &self.params) {
            if honour(&existing.key) && ctx.dst.join(&existing.path).is_file() {
                return Ok(ProcessedImage {
                    link_target_path: Some(existing.path.clone()),
                    asset: Some(existing),
                    status: ImageStatus::Stored { reused: true },
                    vector_failed: None,
                    needs_retry: false,
                });
            }
            keep_id = Some(existing.key);
        }
        if keep_id.is_none()
            && let Some(prev) = assets.find_raster(&sha)
            && prev.status == AssetStatus::VectorFailed
            && prev.svg_params.as_deref() == Some(self.params.as_str())
            && honour(&prev.key)
        {
            let mut out = self.raster.store(
                img,
                ctx,
                &RasterMeta {
                    kind,
                    status: AssetStatus::VectorFailed,
                    svg_params: Some(self.params.clone()),
                },
            )?;
            out.vector_failed =
                Some("vektoriseringen misslyckades tidigare med samma inställningar".to_owned());
            return Ok(out);
        }
        if keep_id.is_none() {
            keep_id = assets.find_vector_by_image(&sha).map(|a| a.key);
        }

        // Förbehandling och anrop.
        let bytes = img.bytes.clone();
        let prepared = tokio::task::spawn_blocking(move || match decoded {
            Some(d) => preprocess::prepare_decoded(&d),
            None => preprocess::prepare(&bytes),
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
        let result = match &prepared {
            Ok(p) => match &self.gate {
                Some(gate) => match gate.ensure_ready().await {
                    Ok(_awake) => self.generate(client, p).await,
                    Err(e) => Err(Failure::Transport(format!(
                        "svg-worker kunde inte väckas: {e}"
                    ))),
                },
                None => self.generate(client, p).await,
            },
            Err(e) => Err(Failure::Invalid(format!(
                "bilden kunde inte förbehandlas: {e}"
            ))),
        };
        let (svg, temperature) = match result {
            Ok(ok) => ok,
            Err(failure) => {
                let (reason, params, retry) = match failure {
                    Failure::Invalid(r) => (r, Some(self.params.clone()), false),
                    Failure::Transport(r) => (r, None, true),
                };
                tracing::warn!(
                    source_path = ctx.source_path,
                    reason,
                    "vectorization failed; storing original raster"
                );
                let mut out = self.raster.store(
                    img,
                    ctx,
                    &RasterMeta {
                        kind,
                        status: AssetStatus::VectorFailed,
                        svg_params: params,
                    },
                )?;
                out.vector_failed = Some(if retry {
                    format!("SVG kunde inte skapas (försöks igen nästa körning): {reason}")
                } else {
                    format!("SVG kunde inte skapas: {reason}")
                });
                out.needs_retry = retry;
                return Ok(out);
            }
        };
        let (width, height) = prepared
            .as_ref()
            .map(|p| (p.width, p.height))
            .unwrap_or((0, 0));

        let id = match keep_id {
            Some(id) => id,
            None => Id::generate().map_err(|e| ImageError::Id(e.to_string()))?,
        };
        let svg = svg_validate::insert_metadata(&svg, id.as_str(), env!("CARGO_PKG_VERSION"))
            .map_err(|e| ImageError::Id(format!("metadata: {e}")))?;
        let path = id.asset_path("svg");
        fsio::write_atomic(&ctx.dst.join(&path), svg.as_bytes()).map_err(|source| {
            ImageError::Io {
                path: path.clone(),
                source,
            }
        })?;
        let asset = AssetRecord {
            key: id,
            path: path.clone(),
            image_sha256: sha,
            svg_params: Some(self.params.clone()),
            kind: AssetKind::Diagram,
            mode: AssetMode::Vector,
            format: "svg".to_owned(),
            width,
            height,
            bytes: svg.len() as u64,
            status: AssetStatus::Ok,
            model: Some(format!(
                "{}@{}",
                self.svg.model_repo, self.svg.model_revision
            )),
            temperature: Some(temperature),
        };
        tracing::info!(source_path = ctx.source_path, asset = %id, temperature, bytes = svg.len(), "SVG generated");
        let canonical = assets.remember(&asset);
        if canonical.key != asset.key {
            let _ = std::fs::remove_file(ctx.dst.join(&path));
            return Ok(ProcessedImage {
                link_target_path: Some(canonical.path.clone()),
                asset: Some(canonical),
                status: ImageStatus::Stored { reused: true },
                vector_failed: None,
                needs_retry: false,
            });
        }
        Ok(ProcessedImage {
            asset: Some(asset),
            link_target_path: Some(path),
            status: ImageStatus::Stored { reused: false },
            vector_failed: None,
            needs_retry: false,
        })
    }
}

impl ImageProcessor for SvgProcessor {
    fn process<'a>(
        &'a self,
        img: &'a ImageData,
        ctx: &'a ImageContext<'a>,
    ) -> BoxFuture<'a, Result<ProcessedImage, ImageError>> {
        Box::pin(self.process_inner(img, ctx))
    }

    fn preflight(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            match &self.client {
                Some(c) => c
                    .check_model()
                    .await
                    .map_err(|e| format!("svg-worker model check failed: {e}")),
                None => Ok(()),
            }
        })
    }
}

#[cfg(test)]
mod tests;
