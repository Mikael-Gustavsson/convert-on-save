//! Mappern mot riktiga Docling-svar i `tests/fixtures/docling-responses/` (FR-05, FR-11).

use super::*;
use crate::images::ImageFormat;

fn fixture(name: &str) -> DoclingDocument {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/docling-responses")
        .join(name);
    let text = std::fs::read_to_string(&p).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn map(name: &str, filetype: &str) -> Mapped {
    map_document(&fixture(name), filetype, &MapOptions::default())
}

/// Sökbar text i ett block (som i den renderade Markdownen).
fn block_text(b: &Block) -> String {
    match b {
        Block::Heading { text, .. } | Block::Paragraph(text) | Block::Code(text) => text.clone(),
        Block::Note(t) => t.clone(),
        Block::List { items, .. } => items.join("\n"),
        Block::Table { rows, .. } => rows
            .iter()
            .map(|r| r.join(" | "))
            .collect::<Vec<_>>()
            .join("\n"),
        Block::Image(img) => format!(
            "{}\n{}",
            img.caption.clone().unwrap_or_default(),
            img.text.clone().unwrap_or_default()
        ),
        Block::Loc(_) => String::new(),
    }
}

/// Läget (närmaste markör ovanför) för första blocket som innehåller `needle`.
/// `Some(None)` = hittat utan markör, `None` = inte hittat.
fn loc_of(blocks: &[Block], needle: &str) -> Option<Option<Location>> {
    let mut current = None;
    for b in blocks {
        if let Block::Loc(l) = b {
            current = Some(l.clone());
        } else if block_text(b).contains(needle) {
            return Some(current);
        }
    }
    None
}

fn locs(blocks: &[Block]) -> Vec<Location> {
    blocks
        .iter()
        .filter_map(|b| match b {
            Block::Loc(l) => Some(l.clone()),
            _ => None,
        })
        .collect()
}

fn count_containing(blocks: &[Block], needle: &str) -> usize {
    blocks
        .iter()
        .filter(|b| block_text(b).contains(needle))
        .count()
}

#[test]
fn fr05_pdf_page_markers_and_table() {
    let m = map("corpus/avtal-leverantor.json", "pdf");
    assert_eq!(m.counts.pages, Some(4));
    assert_eq!(
        locs(&m.blocks),
        (1..=4).map(Location::Page).collect::<Vec<_>>()
    );
    assert_eq!(m.blocks.first(), Some(&Block::Loc(Location::Page(1))));
    let page = |n| Some(Some(Location::Page(n)));
    assert_eq!(loc_of(&m.blocks, "28 februari 2026"), page(1));
    assert_eq!(loc_of(&m.blocks, "Leveranstiden är 14 veckor"), page(2));
    assert_eq!(loc_of(&m.blocks, "vite om 2 500 kronor"), page(2));
    assert_eq!(loc_of(&m.blocks, "Fjällbacka"), page(3));
    assert_eq!(loc_of(&m.blocks, "Göteborgs tingsrätt"), page(4));
    let table = m
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Table { rows, header } => Some((rows, *header)),
            _ => None,
        })
        .unwrap();
    assert!(table.1, "first row is a header row");
    assert_eq!(table.0[0], ["Artikel", "Artikelnummer", "Pris"]);
    assert!(
        table.0.iter().any(
            |r| r.iter().any(|c| c.contains("Fjällbacka")) && r.iter().any(|c| c == "7 990 kr")
        )
    );
    // Section header nivå 1 blir ##, som i Doclings egen Markdown.
    assert!(
        matches!(&m.blocks[1], Block::Heading { level: 2, text } if text.starts_with("Avtal 2024"))
    );
}

#[test]
fn fr05_scanned_pdf_page_markers() {
    let m = map("corpus/skannat-avtal.json", "pdf");
    assert_eq!(m.counts.pages, Some(2));
    assert_eq!(
        loc_of(&m.blocks, "18 400 kronor"),
        Some(Some(Location::Page(1)))
    );
    assert_eq!(
        loc_of(&m.blocks, "24 nycklar"),
        Some(Some(Location::Page(2)))
    );
}

#[test]
fn fr05_fr11_docx_image_and_image_text_without_markers() {
    let m = map("corpus/protokoll-styrgrupp.json", "docx");
    assert!(locs(&m.blocks).is_empty(), "DOCX has no page markers");
    assert_eq!(m.counts, Counts::default());
    assert_eq!(
        m.title.as_deref(),
        Some("Protokoll styrgruppsmöte 2024-09-12")
    );
    let images: Vec<&ImageBlock> = m
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Image(i) => Some(i),
            _ => None,
        })
        .collect();
    assert_eq!(images.len(), 1);
    let img = images[0];
    assert_eq!(ImageFormat::detect(&img.data.bytes), Some(ImageFormat::Png));
    assert_eq!(img.data.mime, "image/png");
    assert!(img.text.as_deref().unwrap().contains("Driftstart vecka 14"));
    assert_eq!(
        img.classification, None,
        "docling-rs does not classify DOCX images"
    );
    // Listan, tabellen och texten efter bilden.
    assert!(m.blocks.iter().any(|b| matches!(b, Block::List { ordered: false, items } if items.len() == 3 && items[1].starts_with("Märta Öberg"))));
    assert_eq!(loc_of(&m.blocks, "Åsa Lindqvist"), Some(None));
    assert_eq!(
        loc_of(&m.blocks, "förlängs till och med december 2025"),
        Some(None)
    );
    assert_eq!(loc_of(&m.blocks, "Örnsköldsvik"), Some(None));
    // Bildens text upprepas inte som stycke.
    assert_eq!(count_containing(&m.blocks, "Driftstart"), 1);
}

#[test]
fn fr11_docx_picture_ocr_description() {
    let m = map("docx-with-image.picture-ocr.json", "docx");
    let img = m
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Image(i) => Some(i),
            _ => None,
        })
        .unwrap();
    assert_eq!(img.text.as_deref(), Some("Källa\nMål"));
    assert!(
        m.blocks
            .iter()
            .any(|b| matches!(b, Block::Table { header: true, .. }))
    );
}

#[test]
fn fr11_pdf_pictures_with_captions_and_classification() {
    let m = map("pdf-with-images.classified.json", "pdf");
    let images: Vec<&ImageBlock> = m
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Image(i) => Some(i),
            _ => None,
        })
        .collect();
    assert_eq!(images.len(), 2);
    assert_eq!(
        images[0].caption.as_deref(),
        Some("Figur 1: Flödesschema från källa till mål.")
    );
    assert_eq!(
        images[0].classification.as_ref().map(|c| c.class.as_str()),
        Some("flow_chart")
    );
    assert_eq!(images[0].text.as_deref(), Some("Källa\nMål"));
    assert_eq!(
        images[1].classification.as_ref().map(|c| c.class.as_str()),
        Some("other")
    );
    // Bildtexten skrivs bara en gång (i bilden, inte som stycke).
    assert_eq!(count_containing(&m.blocks, "Figur 1:"), 1);
    assert_eq!(count_containing(&m.blocks, "Figur 2:"), 1);
    assert_eq!(locs(&m.blocks), [Location::Page(1)]);
}

#[test]
fn fr05_pptx_slide_markers_and_org_chart_text() {
    let m = map("corpus/projektoversikt.json", "pptx");
    assert_eq!(m.counts.slides, Some(5));
    assert_eq!(m.counts.pages, None);
    assert_eq!(
        locs(&m.blocks),
        (1..=5).map(Location::Slide).collect::<Vec<_>>()
    );
    let slide = |n| Some(Some(Location::Slide(n)));
    assert_eq!(
        loc_of(&m.blocks, "handläggningstiden med 30 procent"),
        slide(2)
    );
    assert_eq!(loc_of(&m.blocks, "Ylva Ängström"), slide(3));
    assert_eq!(loc_of(&m.blocks, "4,2 miljoner kronor"), slide(4));
    assert_eq!(loc_of(&m.blocks, "Härnösand"), slide(5));
    assert_eq!(m.title.as_deref(), Some("Projektöversikt Norrsken"));
}

#[test]
fn fr05_xlsx_sheet_markers() {
    let m = map("corpus/budget.json", "xlsx");
    assert_eq!(m.counts.sheets, Some(2));
    assert_eq!(
        locs(&m.blocks),
        [
            Location::Sheet("Budget 2025".into()),
            Location::Sheet("Utfall Q3".into())
        ]
    );
    let row_with = |needle: &str| {
        m.blocks.iter().find_map(|b| match b {
            Block::Table { rows, .. } => rows
                .iter()
                .find(|r| r.iter().any(|c| c.contains(needle)))
                .cloned(),
            _ => None,
        })
    };
    assert!(row_with("Ärendo").unwrap().iter().any(|c| c == "185000"));
    assert!(
        row_with("Öresundsgruppen")
            .unwrap()
            .iter()
            .any(|c| c == "342000")
    );
    assert_eq!(
        loc_of(&m.blocks, "Ärendo"),
        Some(Some(Location::Sheet("Budget 2025".into())))
    );
    assert_eq!(
        loc_of(&m.blocks, "Öresundsgruppen"),
        Some(Some(Location::Sheet("Utfall Q3".into())))
    );
}

#[test]
fn fr05_html_without_markers_and_furniture_title_once() {
    let m = map("corpus/om-projektet.json", "html");
    assert!(locs(&m.blocks).is_empty());
    assert_eq!(count_containing(&m.blocks, "Om projektet Norrsken"), 1);
    assert_eq!(loc_of(&m.blocks, "Åke Fjällström"), Some(None));
    assert!(m.blocks.iter().any(|b| matches!(b, Block::List { items, .. } if items.iter().any(|i| i.contains("Delprojekt Älven")))));
}

#[test]
fn fr05_markdown_and_csv() {
    let m = map("corpus/anteckningar.json", "md");
    assert!(m.blocks.iter().any(|b| matches!(b, Block::List { items, .. } if items.iter().any(|i| i.contains("40 exemplar")))));
    let m = map("corpus/data.json", "csv");
    assert!(m.blocks.iter().any(|b| matches!(b, Block::Table { rows, header: true } if rows.iter().any(|r| r == &["Gällivare", "388"]))));
}

#[test]
fn fr11_standalone_png_text_comes_from_all_texts() {
    let doc = fixture("corpus/organisationsschema.json");
    let text = all_text(&doc, &MapOptions::default());
    for needle in [
        "Förvaltningsorganisation",
        "Kerstin Ålund",
        "Lennart Hägg",
        "Förvaltningsråd",
    ] {
        assert!(text.contains(needle), "{needle} in {text}");
    }
    assert_eq!(text.matches("Kerstin Ålund").count(), 1);
    let text = all_text(&fixture("png-text.json"), &MapOptions::default());
    assert_eq!(
        text,
        "Räksmörgås på Åland\nFakturanummer 12345\nÖver ån går tåget"
    );
    assert_eq!(
        all_text(&fixture("corpus/fjallbild.json"), &MapOptions::default()),
        ""
    );
}

#[test]
fn fr05_tiff_first_page_text() {
    let doc = fixture("corpus/skannad-sida.json");
    let text = all_text(&doc, &MapOptions::default());
    assert!(text.contains("Kiruna") && text.contains("8 oktober 2024"));
}

#[test]
fn page_headers_and_footers_are_skipped_by_default() {
    let doc: DoclingDocument = serde_json::from_str(
        r##"{"body":{"children":[{"$ref":"#/texts/0"},{"$ref":"#/texts/1"},{"$ref":"#/texts/2"}]},
            "texts":[
              {"label":"page_header","text":"Sidhuvud","prov":[{"page_no":1}]},
              {"label":"text","text":"Brödtext","prov":[{"page_no":1}]},
              {"label":"page_footer","text":"Sidfot","prov":[{"page_no":1}]}
            ]}"##,
    )
    .unwrap();
    let m = map_document(&doc, "pdf", &MapOptions::default());
    assert_eq!(
        m.blocks,
        [
            Block::Loc(Location::Page(1)),
            Block::Paragraph("Brödtext".into())
        ]
    );
    let m = map_document(
        &doc,
        "pdf",
        &MapOptions {
            skip_page_furniture: false,
        },
    );
    assert_eq!(m.blocks.len(), 4);
}

#[test]
fn ordered_lists_inline_groups_and_code() {
    let doc: DoclingDocument = serde_json::from_str(
        r##"{"body":{"children":[{"$ref":"#/groups/0"},{"$ref":"#/groups/1"},{"$ref":"#/texts/4"},{"$ref":"#/texts/9"}]},
            "groups":[
              {"label":"ordered_list","children":[{"$ref":"#/texts/0"},{"$ref":"#/texts/1"}]},
              {"label":"inline","children":[{"$ref":"#/texts/2"},{"$ref":"#/texts/3"}]}
            ],
            "texts":[
              {"label":"list_item","text":"ett"},
              {"label":"list_item","text":"två"},
              {"label":"text","text":"Del ett"},
              {"label":"text","text":"del två"},
              {"label":"code","text":"fn main() {}\n"}
            ]}"##,
    )
    .unwrap();
    let m = map_document(&doc, "docx", &MapOptions::default());
    assert_eq!(
        m.blocks,
        [
            Block::List {
                ordered: true,
                items: vec!["ett".into(), "två".into()]
            },
            Block::Paragraph("Del ett del två".into()),
            Block::Code("fn main() {}\n".into()),
        ]
    );
}

#[test]
fn data_uri_and_base64() {
    assert_eq!(decode_base64("aGVq").unwrap(), b"hej");
    assert_eq!(decode_base64("aGVqYQ==").unwrap(), b"heja");
    assert_eq!(decode_base64("aGVqYQ").unwrap(), b"heja");
    assert_eq!(decode_base64("aG Vq\nYQ==").unwrap(), b"heja");
    assert!(decode_base64("a*b").is_none());
    let (mime, bytes) = decode_data_uri("data:image/png;base64,iVBORw0KGgo=").unwrap();
    assert_eq!(mime, "image/png");
    assert_eq!(bytes, b"\x89PNG\r\n\x1a\n");
    assert!(decode_data_uri("data:image/png,raw").is_none());
    assert!(decode_data_uri("https://x/y.png").is_none());
}

#[test]
fn fr07_ocr_pages_from_confidence() {
    // Skannad PDF: båda sidorna OCR:ades (ocr_score satt).
    assert_eq!(
        map("corpus/skannat-avtal.json", "pdf").ocr_pages,
        vec![1, 2]
    );
    // PDF med textlager: ingen sida OCR:ades.
    assert!(
        map("corpus/avtal-leverantor.json", "pdf")
            .ocr_pages
            .is_empty()
    );
    assert!(
        map("pdf-with-images.classified.json", "pdf")
            .ocr_pages
            .is_empty()
    );
    // DOCX saknar konfidens per sida.
    assert!(map("docx-with-image.json", "docx").ocr_pages.is_empty());
}
