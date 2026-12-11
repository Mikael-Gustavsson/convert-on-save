//! Bildflöde: formatdetektering från innehållet, storlekströskel, deduplicering och
//! lagring under `_assets/` (FR-09, FR-12).
//!
//! [`ImageProcessor`] är sömmen mot pipelinen: den tar emot en bild ur ett
//! [`ConvertedDocument`](crate::model::ConvertedDocument) och returnerar var bilden
//! hamnade ([`ProcessedImage`]). [`RasterProcessor`] lagrar originalrastret byte för
//! byte. [`vector::SvgProcessor`] (WP7) ligger framför den: klassificering
//! ([`classify`]), förbehandling ([`preprocess`]), `svg-worker` och validering, med
//! `RasterProcessor` som reserv för foton och misslyckade SVG:er.
//!
//! **Dimensioner** läses ur filhuvudet för PNG, JPEG, GIF, WebP, TIFF och BMP med egen
//! kod (cirka 100 rader): tröskeln kräver ingen avkodning. Pixlar avkodas (crate:n
//! `image`) först för klassificeringen och SVG-förbehandlingen.
//!
//! **Deduplicering:** samma `image_sha256` ger samma rasterasset ([`AssetLookup`]);
//! vektorassets dedupliceras på `(image_sha256, svg_params)`. Ett återanvänt
//! rasterasset vars fil saknas skrivs om på samma sökväg (byten är desamma).

pub mod classify;
pub mod multipage;
pub mod preprocess;
pub mod vector;

use std::path::Path;

use thiserror::Error;

use crate::converters::BoxFuture;
use crate::fsio;
use crate::index::{AssetKind, AssetMode, AssetRecord, AssetStatus, Id};
use crate::model::{Classification, ImageData};

/// Rasterformat som känns igen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    /// PNG.
    Png,
    /// JPEG.
    Jpeg,
    /// GIF.
    Gif,
    /// WebP.
    Webp,
    /// TIFF.
    Tiff,
    /// BMP.
    Bmp,
}

impl ImageFormat {
    /// Formatet ur de första byten (magiska tal), oavsett angiven MIME-typ eller ändelse.
    pub fn detect(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            Some(Self::Gif)
        } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            Some(Self::Webp)
        } else if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
            Some(Self::Tiff)
        } else if bytes.starts_with(b"BM") && bytes.len() >= 26 {
            Some(Self::Bmp)
        } else {
            None
        }
    }

    /// Formatnamnet i indexet (`format`) och som filtyp.
    pub fn name(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Gif => "gif",
            Self::Webp => "webp",
            Self::Tiff => "tiff",
            Self::Bmp => "bmp",
        }
    }

    /// Filändelsen under `_assets/`.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            other => other.name(),
        }
    }

    /// Bredd och höjd ur filhuvudet, om de går att läsa.
    pub fn dimensions(self, b: &[u8]) -> Option<(u32, u32)> {
        match self {
            Self::Png => Some((be32(b, 16)?, be32(b, 20)?)),
            Self::Gif => Some((u32::from(le16(b, 6)?), u32::from(le16(b, 8)?))),
            Self::Bmp => {
                if le32(b, 14)? == 12 {
                    Some((u32::from(le16(b, 18)?), u32::from(le16(b, 20)?)))
                } else {
                    let w = le32(b, 18)? as i32;
                    let h = le32(b, 22)? as i32;
                    Some((w.unsigned_abs(), h.unsigned_abs()))
                }
            }
            Self::Webp => webp_dimensions(b),
            Self::Tiff => tiff_dimensions(b),
            Self::Jpeg => jpeg_dimensions(b),
        }
    }
}

fn be16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn le16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn le32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn le24(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at + 3)?;
    Some(u32::from(s[0]) | u32::from(s[1]) << 8 | u32::from(s[2]) << 16)
}

fn webp_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    match b.get(12..16)? {
        b"VP8 " => Some((
            u32::from(le16(b, 26)? & 0x3FFF),
            u32::from(le16(b, 28)? & 0x3FFF),
        )),
        b"VP8L" => {
            if *b.get(20)? != 0x2F {
                return None;
            }
            let bits = le32(b, 21)?;
            Some(((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1))
        }
        b"VP8X" => Some((le24(b, 24)? + 1, le24(b, 27)? + 1)),
        _ => None,
    }
}

fn tiff_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    let le = b.starts_with(b"II");
    let r16 = |at| if le { le16(b, at) } else { be16(b, at) };
    let r32 = |at| if le { le32(b, at) } else { be32(b, at) };
    let ifd = r32(4)? as usize;
    let n = r16(ifd)? as usize;
    let (mut w, mut h) = (None, None);
    for i in 0..n {
        let e = ifd + 2 + i * 12;
        let tag = r16(e)?;
        let typ = r16(e + 2)?;
        let value = match typ {
            3 => u32::from(r16(e + 8)?),
            4 => r32(e + 8)?,
            _ => continue,
        };
        match tag {
            256 => w = Some(value),
            257 => h = Some(value),
            _ => {}
        }
    }
    Some((w?, h?))
}

fn jpeg_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    while i + 4 <= b.len() {
        if b[i] != 0xFF {
            return None;
        }
        let marker = b[i + 1];
        if marker == 0xFF {
            i += 1; // utfyllnad
            continue;
        }
        if marker == 0x01 || (0xD0..=0xD9).contains(&marker) {
            i += 2;
            continue;
        }
        let len = be16(b, i + 2)? as usize;
        let is_sof = matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF);
        if is_sof {
            let h = be16(b, i + 5)?;
            let w = be16(b, i + 7)?;
            return Some((u32::from(w), u32::from(h)));
        }
        i += 2 + len;
    }
    None
}

/// Fel i bildflödet som gäller hela körningen (t.ex. skrivfel i `DST`). Fel som bara
/// gäller en bild rapporteras som [`ImageStatus::Failed`].
#[derive(Debug, Error)]
pub enum ImageError {
    /// I/O-fel vid skrivning av en asset.
    #[error("cannot write asset {path}: {source}")]
    Io {
        /// Sökvägen.
        path: String,
        /// Underliggande fel.
        source: std::io::Error,
    },
    /// Kunde inte generera ett id.
    #[error("cannot generate asset id: {0}")]
    Id(String),
}

/// Uppslagning av befintliga assets för deduplicering. Pipelinen implementerar den
/// ovanpå indexet plus de assets som skapats under körningen.
pub trait AssetLookup: Send + Sync {
    /// Ett lyckat rasterasset med samma `image_sha256`.
    fn find_raster(&self, image_sha256: &str) -> Option<AssetRecord>;
    /// Ett lyckat vektorasset med samma `(image_sha256, svg_params)` (WP7).
    fn find_vector(&self, image_sha256: &str, svg_params: &str) -> Option<AssetRecord>;
    /// Ett vektorasset för samma bild oavsett `svg_params` (för att behålla id:t vid
    /// `--force-svg` eller ändrade parametrar). Standard: inget.
    fn find_vector_by_image(&self, _image_sha256: &str) -> Option<AssetRecord> {
        None
    }
    /// Sant om assetet skapades (eller genererades om) under den här körningen.
    /// Standard: nej.
    fn is_new(&self, _id: &Id) -> bool {
        false
    }
    /// Registrerar ett nyss skapat asset, så att senare bilder i körningen hittar det.
    /// Returnerar det gällande assetet för samma bild: `asset` självt, eller ett som en
    /// samtidig uppgift hann registrera först (då ska anroparen använda det och ta
    /// bort sin egen fil).
    fn remember(&self, asset: &AssetRecord) -> AssetRecord;
    /// Ersätter ett befintligt asset (samma id) med en ändrad post, t.ex. ett raster som
    /// nu är `vector_failed` (granskningsfix 10), så att senare bilder i körningen ser
    /// ändringen. Standard: inget.
    fn replace(&self, _asset: &AssetRecord) {}
}

/// Sammanhang för en bild.
pub struct ImageContext<'a> {
    /// Målträdets rot.
    pub dst: &'a Path,
    /// Källsökvägen för dokumentet (för loggar).
    pub source_path: &'a str,
    /// Bilder vars kortaste sida är mindre än detta hoppas över.
    pub min_side_px: u32,
    /// Vektorisering avstängd (`--no-svg`); alla bilder blir raster.
    pub no_svg: bool,
    /// Generera om SVG även om `svg_params` är oförändrade (`--force-svg`).
    pub force_svg: bool,
    /// Klass från konverteraren (Doclings bildklassificering), om någon.
    pub classification: Option<&'a Classification>,
    /// Deduplicering.
    pub assets: &'a dyn AssetLookup,
}

/// Utfallet för en bild.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageStatus {
    /// Lagrad (ny fil, eller återanvänd när `reused`).
    Stored {
        /// Ett befintligt asset återanvändes.
        reused: bool,
    },
    /// Medvetet överhoppad (t.ex. under tröskeln).
    Skipped {
        /// Orsak (svenska).
        reason: String,
    },
    /// Kunde inte lagras (t.ex. okänt format); dokumentet blir `partial`.
    Failed {
        /// Orsak (svenska).
        reason: String,
    },
}

/// Resultatet för en bild.
#[derive(Debug, Clone, PartialEq)]
pub struct ProcessedImage {
    /// Assetet som bilden länkar till (`None` om överhoppad/misslyckad).
    pub asset: Option<AssetRecord>,
    /// Filen som länken ska peka på, relativt `DST` (`_assets/<xx>/<id>.<ext>`).
    pub link_target_path: Option<String>,
    /// Utfall.
    pub status: ImageStatus,
    /// Vektoriseringen misslyckades (orsak) och bilden lagrades som raster; dokumentet
    /// blir `partial`.
    pub vector_failed: Option<String>,
    /// Bilden föll tillbaka på grund av ett transportfel (tjänsten nåddes inte,
    /// tidsgräns, 5xx efter omförsök): dokumentet ska konverteras om nästa körning
    /// (`needs_retry` i `doc`-posten, granskningsfix 5).
    pub needs_retry: bool,
}

impl ProcessedImage {
    pub(crate) fn skipped(reason: String) -> Self {
        Self {
            asset: None,
            link_target_path: None,
            status: ImageStatus::Skipped { reason },
            vector_failed: None,
            needs_retry: false,
        }
    }

    pub(crate) fn failed(reason: String) -> Self {
        Self {
            asset: None,
            link_target_path: None,
            status: ImageStatus::Failed { reason },
            vector_failed: None,
            needs_retry: false,
        }
    }
}

/// Bildflödet.
pub trait ImageProcessor: Send + Sync {
    /// Behandlar en bild: tröskel, klassificering, dedup, lagring.
    fn process<'a>(
        &'a self,
        img: &'a ImageData,
        ctx: &'a ImageContext<'a>,
    ) -> BoxFuture<'a, Result<ProcessedImage, ImageError>>;

    /// Kontroll av tjänster innan något skrivs (t.ex. att `svg-worker` serverar rätt
    /// modell). Fel avbryter körningen. Standard: inget att kontrollera.
    fn preflight(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

/// Format och dimensioner (om de gick att läsa) för en bild som ska lagras.
pub(crate) type Probed = (ImageFormat, Option<(u32, u32)>);

/// Format och dimensioner för en bild, eller utfallet om den inte ska lagras
/// (okänt format, under tröskeln).
pub(crate) fn probe(
    img: &ImageData,
    ctx: &ImageContext<'_>,
) -> Result<Probed, Box<ProcessedImage>> {
    let Some(format) = ImageFormat::detect(&img.bytes) else {
        return Err(Box::new(ProcessedImage::failed(format!(
            "okänt bildformat (angiven typ {})",
            if img.mime.is_empty() {
                "saknas"
            } else {
                &img.mime
            }
        ))));
    };
    let dims = format.dimensions(&img.bytes);
    if let Some((w, h)) = dims
        && w.min(h) < ctx.min_side_px
    {
        return Err(Box::new(ProcessedImage::skipped(format!(
            "bilden är {w}×{h} px, under tröskeln {} px",
            ctx.min_side_px
        ))));
    }
    if dims.is_none() {
        tracing::warn!(
            source_path = ctx.source_path,
            format = format.name(),
            "cannot read image dimensions; storing without size check"
        );
    }
    Ok((format, dims))
}

/// Hur ett rasterasset ska märkas i indexet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RasterMeta {
    /// Klass.
    pub kind: AssetKind,
    /// `ok` eller `vector_failed`.
    pub status: AssetStatus,
    /// Vid `vector_failed` efter ett ogiltigt modellsvar: parametrarna som misslyckades
    /// (samma parametrar försöks inte igen utan `--force-svg`).
    pub svg_params: Option<String>,
}

impl Default for RasterMeta {
    fn default() -> Self {
        Self {
            kind: AssetKind::Unknown,
            status: AssetStatus::Ok,
            svg_params: None,
        }
    }
}

/// Lagrar bilder som originalraster under `_assets/`, byte för byte.
#[derive(Debug, Clone, Copy, Default)]
pub struct RasterProcessor;

impl RasterProcessor {
    /// Synkron kärna utan klassificering (`kind` = `unknown`).
    pub fn process_sync(
        &self,
        img: &ImageData,
        ctx: &ImageContext<'_>,
    ) -> Result<ProcessedImage, ImageError> {
        self.store(img, ctx, &RasterMeta::default())
    }

    /// Tröskel, dedup och lagring med given märkning (används också av
    /// [`vector::SvgProcessor`] för foton och som reserv).
    pub fn store(
        &self,
        img: &ImageData,
        ctx: &ImageContext<'_>,
        meta: &RasterMeta,
    ) -> Result<ProcessedImage, ImageError> {
        let (format, dims) = match probe(img, ctx) {
            Ok(p) => p,
            Err(outcome) => return Ok(*outcome),
        };
        let (width, height) = dims.unwrap_or((0, 0));
        let sha = fsio::sha256_hex(&img.bytes);

        if let Some(mut existing) = ctx.assets.find_raster(&sha) {
            let abs = ctx.dst.join(&existing.path);
            if abs.symlink_metadata().is_err() {
                fsio::write_atomic(&abs, &img.bytes).map_err(|source| ImageError::Io {
                    path: existing.path.clone(),
                    source,
                })?;
            }
            // Granskningsfix 10: ett ogiltigt modellsvar (vector_failed med svg_params)
            // för en bild som redan har ett raster (t.ex. från en körning med --no-svg)
            // uppdaterar den posten, så att samma dyra anrop inte görs vid varje
            // omkonvertering. Samma id och fil; bara märkningen ändras.
            if meta.status == AssetStatus::VectorFailed
                && meta.svg_params.is_some()
                && (existing.status != AssetStatus::VectorFailed
                    || existing.svg_params != meta.svg_params)
            {
                existing.status = AssetStatus::VectorFailed;
                existing.svg_params = meta.svg_params.clone();
                existing.kind = meta.kind;
                ctx.assets.replace(&existing);
            }
            return Ok(ProcessedImage {
                link_target_path: Some(existing.path.clone()),
                asset: Some(existing),
                status: ImageStatus::Stored { reused: true },
                vector_failed: None,
                needs_retry: false,
            });
        }

        let id = Id::generate().map_err(|e| ImageError::Id(e.to_string()))?;
        let path = id.asset_path(format.extension());
        fsio::write_atomic(&ctx.dst.join(&path), &img.bytes).map_err(|source| ImageError::Io {
            path: path.clone(),
            source,
        })?;
        let asset = AssetRecord {
            key: id,
            path: path.clone(),
            image_sha256: sha,
            svg_params: meta.svg_params.clone(),
            kind: meta.kind,
            mode: AssetMode::Raster,
            format: format.name().to_owned(),
            width,
            height,
            bytes: img.bytes.len() as u64,
            status: meta.status,
            model: None,
            temperature: None,
        };
        let canonical = ctx.assets.remember(&asset);
        if canonical.key != asset.key {
            // En samtidig uppgift lagrade samma bild först.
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

impl ImageProcessor for RasterProcessor {
    fn process<'a>(
        &'a self,
        img: &'a ImageData,
        ctx: &'a ImageContext<'a>,
    ) -> BoxFuture<'a, Result<ProcessedImage, ImageError>> {
        Box::pin(async move { self.process_sync(img, ctx) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    fn corpus(rel: &str) -> Vec<u8> {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/corpus")
            .join(rel);
        std::fs::read(p).unwrap()
    }

    #[test]
    fn fr09_format_and_dimensions_from_content() {
        let png = corpus("bilder/organisationsschema.png");
        assert_eq!(ImageFormat::detect(&png), Some(ImageFormat::Png));
        let ikon = corpus("bilder/ikon.png");
        assert_eq!(ImageFormat::Png.dimensions(&ikon), Some((16, 16)));
        let jpg = corpus("bilder/fjällbild.jpg");
        assert_eq!(ImageFormat::detect(&jpg), Some(ImageFormat::Jpeg));
        assert_eq!(ImageFormat::Jpeg.dimensions(&jpg), Some((1200, 800)));
        let tif = corpus("bilder/skannad-sida.tiff");
        assert_eq!(ImageFormat::detect(&tif), Some(ImageFormat::Tiff));
        let (w, h) = ImageFormat::Tiff.dimensions(&tif).unwrap();
        assert!(w > 1000 && h > 1000, "{w}x{h}");
        assert_eq!(ImageFormat::Jpeg.extension(), "jpg");

        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&[40, 0, 20, 0]);
        assert_eq!(ImageFormat::detect(&gif), Some(ImageFormat::Gif));
        assert_eq!(ImageFormat::Gif.dimensions(&gif), Some((40, 20)));

        let mut bmp = vec![0u8; 26];
        bmp[0..2].copy_from_slice(b"BM");
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&64i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&(-48i32).to_le_bytes());
        assert_eq!(ImageFormat::detect(&bmp), Some(ImageFormat::Bmp));
        assert_eq!(ImageFormat::Bmp.dimensions(&bmp), Some((64, 48)));

        let mut webp = b"RIFF\0\0\0\0WEBPVP8X".to_vec();
        webp.extend_from_slice(&[0u8; 8]);
        webp.extend_from_slice(&[99, 0, 0, 49, 0, 0]);
        assert_eq!(ImageFormat::detect(&webp), Some(ImageFormat::Webp));
        assert_eq!(ImageFormat::Webp.dimensions(&webp), Some((100, 50)));

        assert_eq!(ImageFormat::detect(b"<svg"), None);
    }

    #[derive(Default)]
    struct MapLookup(Mutex<HashMap<String, AssetRecord>>);
    impl AssetLookup for MapLookup {
        fn find_raster(&self, sha: &str) -> Option<AssetRecord> {
            self.0.lock().unwrap().get(sha).cloned()
        }
        fn find_vector(&self, _: &str, _: &str) -> Option<AssetRecord> {
            None
        }
        fn remember(&self, a: &AssetRecord) -> AssetRecord {
            self.0
                .lock()
                .unwrap()
                .entry(a.image_sha256.clone())
                .or_insert_with(|| a.clone())
                .clone()
        }
    }

    #[test]
    fn fr09_threshold_dedup_and_extension() {
        let dir = tempfile::tempdir().unwrap();
        let lookup = MapLookup::default();
        let ctx = ImageContext {
            dst: dir.path(),
            source_path: "x.docx",
            min_side_px: 32,
            no_svg: true,
            force_svg: false,
            classification: None,
            assets: &lookup,
        };
        let p = RasterProcessor;
        let small = ImageData {
            bytes: corpus("bilder/ikon.png"),
            mime: "image/png".into(),
        };
        let r = p.process_sync(&small, &ctx).unwrap();
        assert!(matches!(r.status, ImageStatus::Skipped { .. }));
        assert!(r.asset.is_none());

        // JPEG angiven som PNG: ändelsen bestäms från innehållet.
        let jpg = ImageData {
            bytes: corpus("bilder/fjällbild.jpg"),
            mime: "image/png".into(),
        };
        let a = p.process_sync(&jpg, &ctx).unwrap();
        assert_eq!(a.status, ImageStatus::Stored { reused: false });
        let asset = a.asset.unwrap();
        assert!(asset.path.ends_with(".jpg"));
        assert_eq!(asset.format, "jpeg");
        assert_eq!((asset.width, asset.height), (1200, 800));
        assert_eq!(
            std::fs::read(dir.path().join(&asset.path)).unwrap(),
            jpg.bytes
        );

        let b = p.process_sync(&jpg, &ctx).unwrap();
        assert_eq!(b.status, ImageStatus::Stored { reused: true });
        assert_eq!(b.asset.unwrap().key, asset.key);

        // Saknad fil för återanvänt asset skrivs om.
        std::fs::remove_file(dir.path().join(&asset.path)).unwrap();
        p.process_sync(&jpg, &ctx).unwrap();
        assert!(dir.path().join(&asset.path).is_file());

        let junk = ImageData {
            bytes: b"not an image".to_vec(),
            mime: String::new(),
        };
        assert!(matches!(
            p.process_sync(&junk, &ctx).unwrap().status,
            ImageStatus::Failed { .. }
        ));
    }
}
