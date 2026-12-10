//! Klassificering av bilder som `diagram` eller `photo` (FR-10).
//!
//! **Ordning:** Doclings klass används när den finns och är säker nog; annars avgör en
//! heuristik på de avkodade pixlarna. Kan bilden inte avkodas blir den `photo`
//! (originalrastret lämnas orört, vilket alltid är ett säkert val).
//!
//! **Doclings klasser** (DocumentFigureClassifier v2.5, 26 klasser, se
//! `docs/steg0-modeller.md` 3.3) mappas så här (standardvärden i
//! `[images.classification]`):
//!
//! | Utfall | Klasser |
//! |---|---|
//! | `photo` (`photo_classes`) | `photograph` |
//! | heuristiken avgör (`heuristic_classes`) | `other`, `full_page_image`, `page_thumbnail` |
//! | `diagram` (alla övriga) | `bar_chart`, `box_plot`, `line_chart`, `pie_chart`, `scatter_plot`, `flow_chart`, `engineering_drawing`, `chemistry_structure`, `geographical_map`, `topographical_map`, `table`, `calendar`, `crossword_puzzle`, `music`, `screenshot_from_computer`, `screenshot_from_manual`, `logo`, `icon`, `signature`, `stamp`, `qr_code`, `bar_code` |
//!
//! Skäl: diagram, ritningar, kartor, tabeller, skärmbilder och logotyper är linjer, ytor
//! och text, som Unlimited-SVG är tränad för; bara fotografier ska behållas som raster.
//! `other`, `full_page_image` och `page_thumbnail` säger inget om innehållet (en
//! helsidesbild kan vara ett foto eller en skannad ritning). En klass med konfidens
//! under `min_confidence` lämnas också till heuristiken.
//!
//! **Heuristiken** räknar på högst cirka 512 × 512 punkter (var *n*:te pixel, utan
//! omsampling, så att inga nya färger uppstår):
//! - *unika färger* (RGB): ritade diagram har få (`diagram_max_unique_colors`, standard
//!   1024), foton tusentals;
//! - *plan andel*: andelen punkter vars högra och undre granne skiljer högst
//!   [`FLAT_TOLERANCE`] per kanal. Diagram med kantutjämning eller JPEG-brus har många
//!   färger men stora plana ytor (`diagram_min_flat_ratio`); foton har brus och
//!   gradienter nästan överallt.
//!
//! Diagram om antalet unika färger är högst `diagram_max_unique_colors` **eller** den
//! plana andelen är minst `diagram_min_flat_ratio`; annars foto. Värdena är
//! kalibrerade mot korpusen (organisationsschemat, diagrammen i PPTX och DOCX: diagram;
//! `fjällbild.jpg`: foto) och ska justeras i utvärderingen.

use std::collections::HashSet;

use image::{DynamicImage, GenericImageView};

use crate::config::ClassificationConfig;
use crate::index::AssetKind;
use crate::model::Classification;

/// Största skillnad per kanal mellan grannar för att en punkt ska räknas som plan.
pub const FLAT_TOLERANCE: u8 = 2;
/// Ungefärligt största antal punkter per sida som heuristiken tittar på.
const SAMPLE_SIDE: u32 = 512;

/// Varifrån klassen kom (för loggar och tester).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Doclings bildklassificering.
    Docling,
    /// Heuristiken på pixlarna.
    Heuristic,
    /// Bilden kunde inte avkodas; foto som standard.
    Undecodable,
}

/// Mått från heuristiken.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PixelStats {
    /// Antal unika RGB-färger bland de undersökta punkterna (högst taket + 1).
    pub unique_colors: u32,
    /// Andel plana punkter (0–1).
    pub flat_ratio: f64,
    /// Antal undersökta punkter.
    pub samples: u64,
}

/// Doclings klass översatt till ett utfall, eller `None` när heuristiken ska avgöra
/// (klassen i `heuristic_classes`, för låg konfidens eller klassificeraren avstängd).
pub fn docling_kind(class: &Classification, cfg: &ClassificationConfig) -> Option<AssetKind> {
    if !cfg.use_docling_classifier || class.class.is_empty() {
        return None;
    }
    if class.confidence.is_some_and(|c| c < cfg.min_confidence) {
        return None;
    }
    if cfg.heuristic_classes.iter().any(|c| c == &class.class) {
        return None;
    }
    if cfg.photo_classes.iter().any(|c| c == &class.class) {
        Some(AssetKind::Photo)
    } else {
        Some(AssetKind::Diagram)
    }
}

/// Mäter unika färger och plan andel. Alfa läggs mot vitt först.
pub fn pixel_stats(img: &DynamicImage, max_colors: u32) -> PixelStats {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return PixelStats {
            unique_colors: 0,
            flat_ratio: 1.0,
            samples: 0,
        };
    }
    let step = w.max(h).div_ceil(SAMPLE_SIDE).max(1);
    let rgba = img.to_rgba8();
    let px = |x: u32, y: u32| -> [u8; 3] {
        let p = rgba.get_pixel(x, y).0;
        let a = u16::from(p[3]);
        let blend = |c: u8| ((u16::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
        [blend(p[0]), blend(p[1]), blend(p[2])]
    };
    let close = |a: [u8; 3], b: [u8; 3]| {
        a.iter()
            .zip(b)
            .all(|(x, y)| x.abs_diff(y) <= FLAT_TOLERANCE)
    };
    let cap = max_colors.saturating_add(1) as usize;
    let mut colors: HashSet<u32> = HashSet::new();
    let (mut samples, mut flat) = (0u64, 0u64);
    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let p = px(x, y);
            if colors.len() < cap {
                colors.insert(u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]));
            }
            let right = (x + step < w).then(|| px(x + step, y));
            let down = (y + step < h).then(|| px(x, y + step));
            if right.is_none_or(|r| close(p, r)) && down.is_none_or(|d| close(p, d)) {
                flat += 1;
            }
            samples += 1;
            x += step;
        }
        y += step;
    }
    PixelStats {
        unique_colors: u32::try_from(colors.len()).unwrap_or(u32::MAX),
        flat_ratio: flat as f64 / samples as f64,
        samples,
    }
}

/// Heuristikens utfall för mätvärdena.
pub fn heuristic_kind(stats: &PixelStats, cfg: &ClassificationConfig) -> AssetKind {
    if stats.unique_colors <= cfg.diagram_max_unique_colors
        || stats.flat_ratio >= cfg.diagram_min_flat_ratio
    {
        AssetKind::Diagram
    } else {
        AssetKind::Photo
    }
}

/// Klassar en bild: Doclings klass om den räcker, annars heuristiken på `decoded`
/// (avkodas vid behov av anroparen; `None` = gick inte att avkoda).
pub fn classify(
    class: Option<&Classification>,
    decoded: impl FnOnce() -> Option<DynamicImage>,
    cfg: &ClassificationConfig,
) -> (AssetKind, Source) {
    if let Some(kind) = class.and_then(|c| docling_kind(c, cfg)) {
        return (kind, Source::Docling);
    }
    match decoded() {
        Some(img) => {
            let stats = pixel_stats(&img, cfg.diagram_max_unique_colors);
            (heuristic_kind(&stats, cfg), Source::Heuristic)
        }
        None => (AssetKind::Photo, Source::Undecodable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::images::preprocess::decode_oriented;
    use std::path::Path;

    fn fixture(rel: &str) -> Vec<u8> {
        std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures")
                .join(rel),
        )
        .unwrap()
    }

    /// Första bilden (data-URI) i ett Docling-svar i `docling-responses/`.
    fn first_picture(rel: &str) -> Vec<u8> {
        let v: serde_json::Value =
            serde_json::from_slice(&fixture(&format!("docling-responses/{rel}"))).unwrap();
        let doc = v
            .get("document")
            .and_then(|d| d.get("json_content"))
            .unwrap_or(&v);
        let uri = doc["pictures"][0]["image"]["uri"].as_str().unwrap();
        crate::clients::docling::mapper::decode_data_uri(uri)
            .unwrap()
            .1
    }

    fn kind_of(bytes: &[u8]) -> (AssetKind, PixelStats) {
        let cfg = ClassificationConfig::default();
        let img = decode_oriented(bytes).unwrap();
        let stats = pixel_stats(&img, cfg.diagram_max_unique_colors);
        (heuristic_kind(&stats, &cfg), stats)
    }

    #[test]
    fn fr10_docling_class_mapping() {
        let cfg = ClassificationConfig::default();
        let k = |name: &str, conf: Option<f64>| {
            docling_kind(
                &Classification {
                    class: name.into(),
                    confidence: conf,
                },
                &cfg,
            )
        };
        assert_eq!(k("photograph", Some(0.9)), Some(AssetKind::Photo));
        for c in [
            "flow_chart",
            "bar_chart",
            "engineering_drawing",
            "screenshot_from_computer",
            "geographical_map",
            "table",
            "logo",
            "icon",
        ] {
            assert_eq!(k(c, Some(0.9)), Some(AssetKind::Diagram), "{c}");
        }
        assert_eq!(k("flow_chart", None), Some(AssetKind::Diagram));
        // Osäkert eller innehållslöst: heuristiken avgör.
        assert_eq!(k("flow_chart", Some(0.1)), None);
        assert_eq!(k("other", Some(0.9)), None);
        assert_eq!(k("full_page_image", Some(0.9)), None);
        let off = ClassificationConfig {
            use_docling_classifier: false,
            ..ClassificationConfig::default()
        };
        assert_eq!(docling_kind(&Classification::new("photograph"), &off), None);
    }

    #[test]
    fn fr10_heuristic_on_corpus() {
        let cases = [
            (
                "organisationsschema.png",
                fixture("corpus/bilder/organisationsschema.png"),
                AssetKind::Diagram,
            ),
            (
                "fjällbild.jpg",
                fixture("corpus/bilder/fjällbild.jpg"),
                AssetKind::Photo,
            ),
            (
                "pptx org chart",
                fixture("images/pptx-org-chart.png"),
                AssetKind::Diagram,
            ),
            (
                "docx diagram",
                first_picture("corpus/protokoll-styrgrupp.json"),
                AssetKind::Diagram,
            ),
        ];
        for (name, bytes, expected) in cases {
            let (kind, stats) = kind_of(&bytes);
            eprintln!("{name}: {stats:?} -> {kind:?}");
            assert_eq!(kind, expected, "{name}: {stats:?}");
        }
    }

    #[test]
    fn fr10_classify_order_and_undecodable() {
        let cfg = ClassificationConfig::default();
        let photo = fixture("corpus/bilder/fjällbild.jpg");
        // Doclings klass vinner över heuristiken.
        let c = Classification {
            class: "flow_chart".into(),
            confidence: Some(0.8),
        };
        assert_eq!(
            classify(Some(&c), || decode_oriented(&photo).ok(), &cfg),
            (AssetKind::Diagram, Source::Docling)
        );
        assert_eq!(
            classify(None, || decode_oriented(&photo).ok(), &cfg),
            (AssetKind::Photo, Source::Heuristic)
        );
        assert_eq!(
            classify(None, || None, &cfg),
            (AssetKind::Photo, Source::Undecodable)
        );
    }

    #[test]
    fn fr10_synthetic_extremes() {
        let cfg = ClassificationConfig::default();
        // Tvåfärgad bild: diagram.
        let mut flat = image::RgbImage::from_pixel(100, 80, image::Rgb([255, 255, 255]));
        for x in 10..90 {
            flat.put_pixel(x, 40, image::Rgb([0, 0, 0]));
        }
        let s = pixel_stats(
            &DynamicImage::ImageRgb8(flat),
            cfg.diagram_max_unique_colors,
        );
        assert_eq!(s.unique_colors, 2);
        assert_eq!(heuristic_kind(&s, &cfg), AssetKind::Diagram);
        // Brus överallt: foto.
        let mut state = 0x1234_5678u32;
        let noise = image::RgbImage::from_fn(200, 200, |_, _| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let b = state.to_le_bytes();
            image::Rgb([b[0], b[1], b[2]])
        });
        let s = pixel_stats(
            &DynamicImage::ImageRgb8(noise),
            cfg.diagram_max_unique_colors,
        );
        assert!(s.unique_colors > cfg.diagram_max_unique_colors);
        assert_eq!(heuristic_kind(&s, &cfg), AssetKind::Photo);
    }
}
