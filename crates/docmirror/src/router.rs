//! Routing av källfiler till konverteringsväg (FR-07).
//!
//! **Första val ([`route_for`])** görs på filändelsen och, om ändelsen saknas eller är
//! okänd, på magiska byte i filens början:
//!
//! | Filtyp | Väg |
//! |---|---|
//! | `pdf`, `docx`, `pptx`, `xlsx`, `html`/`htm`, `md`, `csv`, `txt` | native (Docling) |
//! | `png`, `jpg`/`jpeg`, `tif`/`tiff`, `bmp`, `webp`, `gif` | native (Docling med OCR) |
//! | arkiv (`zip`, `7z`, `tar`, `gz`, `tgz`, `bz2`, `xz`, `rar`) | unsupported |
//! | allt annat | unsupported |
//!
//! Arkiv blir `unsupported` trots att docling-rs packar upp zip, eftersom en `.md` per
//! källfil då inte går att upprätthålla (se `tests/fixtures/README.md`).
//!
//! **Omroutning ([`refine_route`])** efter native-konvertering (WP6): en PDF räknas som
//! skannad (textfattig) när dess **textlager** har färre icke-blanka tecken per sida än
//! `vlm.min_chars_per_page` (standard 50). Text på sidor som Docling OCR:ade (sidan
//! saknade textlager; `confidence.pages[n].ocr_score` satt, se
//! [`ConvertedDocument::ocr_pages`]) och bildtext räknas inte som textlager. Policy:
//! skannad → VLM om VLM-vägen är påslagen (`vlm.enabled`, inte `--no-vlm`), annars
//! behålls native-resultatet, som redan är gjort med OCR (Tesseract, `swe`). Misslyckas
//! VLM behåller `pipeline` native-resultatet med status `partial`.
//!
//! **Fristående bilder** (PNG, JPEG, TIFF …) går alltid native med OCR, också när VLM
//! är påslagen (beslut WP6): Tesseract `swe` är verifierad på svenska, medan Granite
//! Docling V2 saknar svenska i modellkortet, och bildflödet behöver ändå bildens egna
//! byte. Avvikelsen från specifikationen ("bilder som innehåller text via VLM") står i
//! `docs/beslut/0058-fristaende-bilder-native-ocr.md`.

use crate::model::{Block, ConvertedDocument, Location, Route};

/// Resultatet av första routningen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteDecision {
    /// Väg.
    pub route: Route,
    /// Filtyp (gemener, utan punkt), t.ex. `pdf`; `bin` om typen inte kunde avgöras.
    pub filetype: String,
    /// Förklaring för `unsupported` (svenska, skrivs i `.md`).
    pub reason: Option<String>,
}

const NATIVE_DOCUMENTS: &[&str] = &["pdf", "docx", "pptx", "xlsx", "html", "md", "csv", "txt"];
const NATIVE_IMAGES: &[&str] = &["png", "jpeg", "tiff", "bmp", "webp", "gif"];
const ARCHIVES: &[&str] = &["zip", "7z", "tar", "gz", "tgz", "bz2", "xz", "rar"];

/// Kanonisk filtyp för en ändelse (gemener): `htm` → `html`, `jpg` → `jpeg`, `tif` → `tiff`.
fn canonical(ext: &str) -> String {
    match ext {
        "htm" => "html".to_owned(),
        "jpg" => "jpeg".to_owned(),
        "tif" => "tiff".to_owned(),
        "markdown" => "md".to_owned(),
        other => other.to_owned(),
    }
}

/// Filtyp från magiska byte, om den känns igen.
pub fn sniff(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(b"%PDF-") {
        return Some("pdf");
    }
    if let Some(fmt) = crate::images::ImageFormat::detect(head) {
        return Some(fmt.name());
    }
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        return Some("zip");
    }
    if head.starts_with(b"7z\xBC\xAF\x27\x1C") {
        return Some("7z");
    }
    if head.starts_with(&[0x1F, 0x8B]) {
        return Some("gz");
    }
    if head.len() > 262 && &head[257..262] == b"ustar" {
        return Some("tar");
    }
    None
}

/// Väljer väg för en källfil utifrån dess relativa sökväg och de första byten.
pub fn route_for(source_path: &str, head: &[u8]) -> RouteDecision {
    let name = source_path.rsplit('/').next().unwrap_or(source_path);
    let ext = name
        .rsplit_once('.')
        .filter(|(stem, _)| !stem.is_empty())
        .map(|(_, e)| canonical(&e.to_lowercase()));
    let known = |t: &str| {
        NATIVE_DOCUMENTS.contains(&t) || NATIVE_IMAGES.contains(&t) || ARCHIVES.contains(&t)
    };
    let filetype = match ext {
        Some(e) if known(&e) => e,
        Some(e) => sniff(head).map(str::to_owned).unwrap_or(e),
        None => sniff(head).unwrap_or("bin").to_owned(),
    };

    let (route, reason) = if NATIVE_DOCUMENTS.contains(&filetype.as_str())
        || NATIVE_IMAGES.contains(&filetype.as_str())
    {
        (Route::Native, None)
    } else if ARCHIVES.contains(&filetype.as_str()) {
        (
            Route::Unsupported,
            Some(format!(
                "arkivformatet {} stöds inte; packa upp arkivet i källträdet för att göra innehållet sökbart",
                filetype.to_uppercase()
            )),
        )
    } else {
        (
            Route::Unsupported,
            Some(format!(
                "filformatet {} stöds inte av docmirror",
                filetype.to_uppercase()
            )),
        )
    };
    RouteDecision {
        route,
        filetype,
        reason,
    }
}

/// Inställningar för omroutning efter native-konvertering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoutePolicy {
    /// VLM-vägen är påslagen.
    pub vlm_enabled: bool,
    /// Färre tecken text per sida än så här räknas som skannat.
    pub min_chars_per_page: usize,
}

impl Default for RoutePolicy {
    fn default() -> Self {
        Self {
            vlm_enabled: true,
            min_chars_per_page: 50,
        }
    }
}

/// Filtyper som kan vara skannade (sidbaserade, kan sakna textlager).
const SCANNABLE: &[&str] = &["pdf"];

/// Föreslår en ny väg efter ett native-resultat: `Some(Route::Vlm)` för en skannad PDF
/// när VLM är påslagen, annars `None` (behåll resultatet).
pub fn refine_route(native: &ConvertedDocument, policy: &RoutePolicy) -> Option<Route> {
    if native.route != Route::Native
        || !policy.vlm_enabled
        || !SCANNABLE.contains(&native.filetype.as_str())
        || native.status == crate::model::DocStatus::Failed
        || native.status == crate::model::DocStatus::Unsupported
    {
        return None;
    }
    let pages = native.counts.pages.unwrap_or(1).max(1) as usize;
    (text_layer_chars(native) < policy.min_chars_per_page * pages).then_some(Route::Vlm)
}

/// Antal icke-blanka tecken i textlagret: textblock (inte bildtext) som inte ligger på
/// en OCR:ad sida. Ett block hör till sidan i närmaste `page=`-markör ovanför.
fn text_layer_chars(doc: &ConvertedDocument) -> usize {
    let count = |s: &str| s.chars().filter(|c| !c.is_whitespace()).count();
    let mut page: Option<u32> = None;
    doc.blocks
        .iter()
        .map(|b| match b {
            Block::Loc(Location::Page(n)) => {
                page = Some(*n);
                0
            }
            _ if page.is_some_and(|p| doc.ocr_pages.contains(&p)) => 0,
            Block::Heading { text, .. } => count(text),
            Block::Paragraph(t) | Block::Code(t) => count(t),
            Block::List { items, .. } => items.iter().map(|i| count(i)).sum(),
            Block::Table { rows, .. } => rows.iter().flatten().map(|c| count(c)).sum(),
            Block::Loc(_) | Block::Image(_) | Block::Note(_) => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Counts, DocStatus};

    fn route(path: &str) -> (Route, String) {
        let d = route_for(path, b"");
        (d.route, d.filetype)
    }

    #[test]
    fn fr07_route_table() {
        for (path, ft) in [
            ("a/b.pdf", "pdf"),
            ("x.DOCX", "docx"),
            ("p.pptx", "pptx"),
            ("e.xlsx", "xlsx"),
            ("w.htm", "html"),
            ("w.html", "html"),
            ("n.md", "md"),
            ("d.csv", "csv"),
            ("t.txt", "txt"),
            ("i.png", "png"),
            ("i.JPG", "jpeg"),
            ("i.jpeg", "jpeg"),
            ("s.tif", "tiff"),
            ("s.tiff", "tiff"),
            ("b.bmp", "bmp"),
            ("w.webp", "webp"),
            ("g.gif", "gif"),
        ] {
            assert_eq!(route(path), (Route::Native, ft.to_owned()), "{path}");
        }
        for (path, ft) in [
            ("övrigt/arkiv.zip", "zip"),
            ("a.7z", "7z"),
            ("a.tar", "tar"),
            ("a.gz", "gz"),
            ("övrigt/ritning.dwg", "dwg"),
            ("noext", "bin"),
        ] {
            let d = route_for(path, b"");
            assert_eq!((d.route, d.filetype.as_str()), (Route::Unsupported, ft));
            assert!(d.reason.is_some());
        }
    }

    #[test]
    fn fr07_magic_bytes_when_extension_is_missing_or_unknown() {
        assert_eq!(route_for("rapport", b"%PDF-1.7").filetype, "pdf");
        assert_eq!(route_for("rapport", b"%PDF-1.7").route, Route::Native);
        assert_eq!(route_for("bild.dat", b"\x89PNG\r\n\x1a\n").filetype, "png");
        assert_eq!(route_for("x.bin", b"PK\x03\x04").route, Route::Unsupported);
        // En dold fil som bara heter ".profile" har ingen ändelse.
        assert_eq!(route_for(".profile", b"").filetype, "bin");
    }

    fn pdf(text: &str, pages: u32) -> ConvertedDocument {
        let mut d = ConvertedDocument::empty("pdf", Route::Native, DocStatus::Ok, None);
        d.counts = Counts {
            pages: Some(pages),
            ..Counts::default()
        };
        d.blocks.push(Block::Paragraph(text.to_owned()));
        d
    }

    #[test]
    fn fr07_scanned_pdf_goes_to_vlm_when_enabled() {
        let policy = RoutePolicy::default();
        assert_eq!(refine_route(&pdf("", 2), &policy), Some(Route::Vlm));
        assert_eq!(refine_route(&pdf(&"ord ".repeat(100), 2), &policy), None);
        let no_vlm = RoutePolicy {
            vlm_enabled: false,
            ..policy
        };
        assert_eq!(refine_route(&pdf("", 2), &no_vlm), None);
        let mut docx = pdf("", 1);
        docx.filetype = "docx".into();
        assert_eq!(refine_route(&docx, &policy), None);
    }

    /// Två sidor med `page=`-markörer och mycket text per sida.
    fn two_page_pdf(ocr_pages: Vec<u32>) -> ConvertedDocument {
        let mut d = pdf("", 2);
        d.blocks = vec![
            Block::Loc(Location::Page(1)),
            Block::Paragraph(
                "TILLÄGGSAVTAL NR 7 gäller lokalen på Storgatan 12 i Skellefteå".into(),
            ),
            Block::Loc(Location::Page(2)),
            Block::Paragraph(
                "Totalt 24 nycklar har lämnats ut till Björn Säterberg i Sundsvall".into(),
            ),
        ];
        d.ocr_pages = ocr_pages;
        d
    }

    #[test]
    fn fr07_ocr_text_does_not_count_as_text_layer() {
        let policy = RoutePolicy::default();
        // Textlager på båda sidorna: native.
        assert_eq!(refine_route(&two_page_pdf(vec![]), &policy), None);
        // Båda sidorna OCR:ade (skannat, mycket OCR-text): VLM.
        assert_eq!(
            refine_route(&two_page_pdf(vec![1, 2]), &policy),
            Some(Route::Vlm)
        );
        // En av två sidor skannad: textlagret räcker inte för två sidor (< 100 tecken).
        assert_eq!(
            refine_route(&two_page_pdf(vec![2]), &policy),
            Some(Route::Vlm)
        );
        let lenient = RoutePolicy {
            min_chars_per_page: 20,
            ..policy
        };
        assert_eq!(refine_route(&two_page_pdf(vec![2]), &lenient), None);
        // Utan VLM behålls native med OCR.
        let no_vlm = RoutePolicy {
            vlm_enabled: false,
            ..policy
        };
        assert_eq!(refine_route(&two_page_pdf(vec![1, 2]), &no_vlm), None);
    }

    #[test]
    fn fr07_standalone_images_stay_native() {
        let mut png = two_page_pdf(vec![1, 2]);
        png.filetype = "png".into();
        assert_eq!(refine_route(&png, &RoutePolicy::default()), None);
        assert_eq!(
            route_for("bilder/skannad-sida.tiff", b"").route,
            Route::Native
        );
    }
}
