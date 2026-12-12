//! Rendering av ett [`ConvertedDocument`] till Markdown och atomisk skrivning till `DST`
//! (FR-02, FR-03, FR-04).
//!
//! Filens uppbyggnad (publikt gränssnitt, se `docs/kontrakt/utdata.md`):
//!
//! 1. YAML-frontmatter mellan `---`-rader. Skrivs för hand (inget YAML-bibliotek): alla
//!    strängar som YAML-strängar med dubbla citattecken och escape (`\"`, `\\`, `\n`,
//!    `\uXXXX` för styrtecken), tal som tal, saknade värden som `null`.
//! 2. En tom rad och källraden:
//!    `> Källa: [namn](<source_url>) · PDF · 12 sidor · ändrad 2026-11-02 · konverterad 2026-12-10`.
//!    Länkmålet står inom `<…>` (giltigt i CommonMark även när det, utan
//!    `source_url_base`, är `source_path` med mellanslag). Antal anges som `sidor`,
//!    `bilder` (PPTX) eller `blad` (XLSX), i singular för 1.
//! 3. Blocken, åtskilda av tomma rader: lägesmarkörer `<!-- docmirror:loc page=3 -->`
//!    på egen rad, rubriker, ett stycke per rad, listor, Markdown-tabeller (`|` escapas,
//!    radbrytningar i celler slås ihop), kod i staket, bilder som
//!    `![bildtext eller "Bild N"](../_assets/xx/<id>.<ext>)` (N = bildens ordningsnummer
//!    i dokumentet, aldrig filnamnet) följt av bildtextblocket
//!    `<!-- docmirror:image-text <id> -->` … `<!-- /docmirror:image-text -->` med en rad
//!    per OCR-rad (tomma rader och lösa tabellstreck `|` i radens början/slut tas bort).
//!    Överhoppade och misslyckade bilder blir en HTML-kommentar
//!    (`<!-- docmirror:image-skipped … -->`, `<!-- docmirror:image-failed … -->`).
//! 4. `unsupported`/`failed` utan innehåll: en förklarande rad efter källraden.
//!
//! All innehållstext går genom [`text::normalize`]; `source_path` och `source_url`
//! skrivs exakt.

use std::fmt::Write as _;
use std::path::Path;

use crate::config::NormalizeConfig;
use crate::fsio;
use crate::index::{DocStatus, Id};
use crate::model::{Block, ConvertedDocument, ImageBlock, Location, Route};
use crate::paths;
use crate::text;

/// Metadata om källfilen och `.md`-filen som inte kommer från konverteraren.
#[derive(Debug, Clone, Copy)]
pub struct DocMeta<'a> {
    /// Dokumentets id.
    pub id: &'a Id,
    /// Sökväg relativt `SRC`, exakt som på disk.
    pub source_path: &'a str,
    /// Länk till originalet; `None` om `source_url_base` saknas.
    pub source_url: Option<&'a str>,
    /// `.md`-filens sökväg relativt `DST` (för relativa länkar).
    pub md_path: &'a str,
    /// Källfilens storlek.
    pub source_size: u64,
    /// Källfilens mtime (RFC 3339, UTC).
    pub source_mtime: &'a str,
    /// Källfilens SHA-256.
    pub source_sha256: &'a str,
    /// När filen konverterades (RFC 3339, UTC).
    pub converted_at: &'a str,
    /// Vid namnkollision: källsökvägen som behöll namnet.
    pub collides_with: Option<&'a str>,
}

/// Vad en bild i dokumentet blev, i samma ordning som bildblocken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderedImage {
    /// Lagrad under `_assets/`.
    Linked {
        /// Assetets id.
        id: Id,
        /// Filen relativt `DST`.
        target: String,
    },
    /// Överhoppad (orsak).
    Skipped(String),
    /// Misslyckad (orsak).
    Failed(String),
}

/// Asset-id:n i dokumentordning (för frontmatter och `doc`-posten).
pub fn asset_ids(images: &[RenderedImage]) -> Vec<Id> {
    images
        .iter()
        .filter_map(|i| match i {
            RenderedImage::Linked { id, .. } => Some(*id),
            _ => None,
        })
        .collect()
}

/// YAML-sträng med dubbla citattecken.
pub fn yaml_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}') => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn yaml_opt(s: Option<&str>) -> String {
    s.map_or_else(|| "null".to_owned(), yaml_str)
}

/// Datumdelen (`YYYY-MM-DD`) av en RFC 3339-tidpunkt.
fn date(ts: &str) -> &str {
    ts.get(..10).unwrap_or(ts)
}

/// En rad: radbrytningar och blanktecken runt dem slås ihop till ett mellanslag.
fn one_line(s: &str) -> String {
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Länktext: `\`, `[` och `]` escapas (inget annat, så att namnet förblir sökbart).
fn link_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in one_line(s).chars() {
        if matches!(c, '\\' | '[' | ']') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Text som ska stå inne i en HTML-kommentar: får inte avsluta kommentaren. `--` delas
/// upp tills inga två bindestreck står i följd (granskningsfix 12): en enda ersättning
/// lämnade `--->` som `- -->`. Utan `--` finns varken `-->`, `--!>` eller `<!--` kvar.
fn comment_text(s: &str) -> String {
    let mut t = one_line(s);
    while t.contains("--") {
        t = t.replace("--", "- -");
    }
    t
}

/// Neutraliserar text ur källan som ser ut som våra markörer (granskningsfix 13,
/// 2026-12-11): `<!-- docmirror:` och `<!-- /docmirror:` (oavsett blanktecken efter
/// `<!--` och skiftläge i `docmirror`) skrivs som `&lt;!-- docmirror:` respektive
/// `&lt;!-- /docmirror:`. Gäller stycken, rubriker, listpunkter, tabellceller, kod,
/// bildtexter och bildtextblock, så att en konsument aldrig tar källtext för en
/// lägesmarkör eller ett bildtextblock. Texten förblir sökbar (`docmirror:` står kvar).
pub fn neutralize_markers(s: &str) -> String {
    const OPEN: &str = "<!--";
    const NAME: &str = "docmirror:";
    if !s.contains(OPEN) {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len() + 8);
    let mut rest = s;
    while let Some(pos) = rest.find(OPEN) {
        let after = &rest[pos + OPEN.len()..];
        let body = after.trim_start();
        let body = body.strip_prefix('/').unwrap_or(body);
        let is_marker = body
            .get(..NAME.len())
            .is_some_and(|b| b.eq_ignore_ascii_case(NAME));
        out.push_str(&rest[..pos]);
        out.push_str(if is_marker { "&lt;!--" } else { OPEN });
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Citerad sträng i en lägesmarkör: `\` och `"` escapas, `-->` bryts.
fn loc_quoted(s: &str) -> String {
    let escaped = one_line(s)
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace("-->", "--&gt;");
    format!("\"{escaped}\"")
}

/// Lägesmarkören för ett läge.
pub fn loc_marker(loc: &Location) -> String {
    let body = match loc {
        Location::Page(n) => format!("page={n}"),
        Location::Slide(n) => format!("slide={n}"),
        Location::Sheet(s) => format!("sheet={}", loc_quoted(s)),
        Location::Part(s) => format!("part={}", loc_quoted(s)),
    };
    format!("<!-- docmirror:loc {body} -->")
}

fn plural(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Källraden (FR-04). Utan `source_url` används `source_path`.
pub fn source_line(doc: &ConvertedDocument, meta: &DocMeta<'_>, norm: &NormalizeConfig) -> String {
    let name = meta
        .source_path
        .rsplit('/')
        .next()
        .unwrap_or(meta.source_path);
    let target = match meta.source_url {
        Some(url) => url.to_owned(),
        None => meta
            .source_path
            .replace('<', "%3C")
            .replace('>', "%3E")
            .replace('\n', "%0A")
            .replace('\r', "%0D"),
    };
    let mut parts = vec![
        format!(
            "> Källa: [{}](<{target}>)",
            link_text(&text::normalize(name, norm))
        ),
        doc.filetype.to_uppercase(),
    ];
    if let Some(n) = doc.counts.pages {
        parts.push(plural(n, "sida", "sidor"));
    }
    if let Some(n) = doc.counts.slides {
        parts.push(plural(n, "bild", "bilder"));
    }
    if let Some(n) = doc.counts.sheets {
        parts.push(plural(n, "blad", "blad"));
    }
    parts.push(format!("ändrad {}", date(meta.source_mtime)));
    parts.push(format!("konverterad {}", date(meta.converted_at)));
    parts.join(" · ")
}

fn status_str(s: DocStatus) -> &'static str {
    match s {
        DocStatus::Ok => "ok",
        DocStatus::Partial => "partial",
        DocStatus::Unsupported => "unsupported",
        DocStatus::Failed => "failed",
    }
}

/// Frontmatter (med avslutande `---\n`).
pub fn frontmatter(doc: &ConvertedDocument, meta: &DocMeta<'_>, assets: &[Id]) -> String {
    let mut f = String::from("---\n");
    let mut kv = |k: &str, v: String| {
        let _ = writeln!(f, "{k}: {v}");
    };
    kv("id", yaml_str(meta.id.as_str()));
    kv("source_path", yaml_str(meta.source_path));
    kv("source_url", yaml_opt(meta.source_url));
    kv("filetype", yaml_str(&doc.filetype));
    if let Some(t) = &doc.title {
        kv("title", yaml_str(t));
    }
    if let Some(n) = doc.counts.pages {
        kv("pages", n.to_string());
    }
    if let Some(n) = doc.counts.slides {
        kv("slides", n.to_string());
    }
    if let Some(n) = doc.counts.sheets {
        kv("sheets", n.to_string());
    }
    kv("source_size", meta.source_size.to_string());
    kv("source_mtime", yaml_str(meta.source_mtime));
    kv("source_sha256", yaml_str(meta.source_sha256));
    let route = doc.route.to_index().map(|_| doc.route.as_str());
    kv("route", yaml_opt(route));
    kv(
        "backend",
        yaml_opt(Some(doc.backend.as_str()).filter(|b| !b.is_empty())),
    );
    if doc.versions.is_empty() {
        kv("versions", "{}".to_owned());
    } else {
        kv("versions", String::new());
    }
    for (k, v) in &doc.versions {
        let _ = writeln!(f, "  {}: {}", yaml_str(k), yaml_str(v));
    }
    let mut kv = |k: &str, v: String| {
        let _ = writeln!(f, "{k}: {v}");
    };
    kv("converted_at", yaml_str(meta.converted_at));
    kv("status", yaml_str(status_str(doc.status)));
    kv("status_reason", yaml_opt(doc.status_reason.as_deref()));
    if let Some(c) = meta.collides_with {
        kv("collides_with", yaml_str(c));
    }
    if assets.is_empty() {
        kv("assets", "[]".to_owned());
    } else {
        kv("assets", String::new());
        for a in assets {
            let _ = writeln!(f, "  - {}", yaml_str(a.as_str()));
        }
    }
    f.push_str("---\n");
    // Rader som `versions: ` får inget avslutande blanksteg.
    f.replace(": \n", ":\n")
}

fn render_table(rows: &[Vec<String>], header: bool, norm: &NormalizeConfig) -> Option<String> {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if cols == 0 {
        return None;
    }
    let cell = |s: &str| neutralize_markers(&text::table_cell(s, norm)).replace('|', "\\|");
    let row_line = |row: &[String]| {
        let mut line = String::from("|");
        for i in 0..cols {
            let c = row.get(i).map(|s| cell(s)).unwrap_or_default();
            let _ = write!(line, " {c} |");
        }
        line
    };
    let mut out = Vec::new();
    let body = if header {
        out.push(row_line(&rows[0]));
        &rows[1..]
    } else {
        out.push(row_line(&vec![String::new(); cols]));
        rows
    };
    out.push(format!("|{}", " --- |".repeat(cols)));
    out.extend(body.iter().map(|r| row_line(r)));
    Some(out.join("\n"))
}

fn render_code(code: &str, norm: &NormalizeConfig) -> String {
    let code = neutralize_markers(&text::normalize(code, norm));
    let mut longest = 0;
    let mut run = 0;
    for c in code.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}\n{}\n{fence}", code.trim_end_matches('\n'))
}

/// En OCR-rad utan lösa tabellstreck: `| Styrgrupp |` → `Styrgrupp` (Tesseract läser
/// ramar och boxkanter som `|`). Streck inne i raden lämnas.
fn strip_pipes(line: &str) -> &str {
    line.trim_matches(|c: char| c == '|' || c.is_whitespace())
}

/// Bildens text: en rad per OCR-rad, utan tomma rader och lösa tabellstreck.
pub fn image_text(s: &str, norm: &NormalizeConfig) -> String {
    neutralize_markers(&text::normalize(s, norm))
        .lines()
        .map(strip_pipes)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn render_image(
    img: &ImageBlock,
    ordinal: usize,
    rendered: Option<&RenderedImage>,
    md_path: &str,
    norm: &NormalizeConfig,
) -> String {
    let norm_text = |s: &str| image_text(s, norm);
    let text = img.text.as_deref().map(norm_text).filter(|t| !t.is_empty());
    let caption = img
        .caption
        .as_deref()
        .map(|c| neutralize_markers(&one_line(&text::paragraph(c, norm))))
        .filter(|c| !c.is_empty());
    let mut out = Vec::new();
    match rendered {
        Some(RenderedImage::Linked { id, target }) => {
            let fallback = format!("Bild {ordinal}");
            let alt = caption.as_deref().unwrap_or(&fallback);
            out.push(format!(
                "![{}]({})",
                link_text(alt),
                paths::relative_link(md_path, target)
            ));
            if let Some(t) = text {
                out.push(format!("<!-- docmirror:image-text {id} -->"));
                out.push(t);
                out.push("<!-- /docmirror:image-text -->".to_owned());
            }
        }
        other => {
            let comment = match other {
                Some(RenderedImage::Skipped(r)) => {
                    format!("<!-- docmirror:image-skipped {} -->", comment_text(r))
                }
                Some(RenderedImage::Failed(r)) => {
                    format!("<!-- docmirror:image-failed {} -->", comment_text(r))
                }
                _ => "<!-- docmirror:image-failed bilden behandlades inte -->".to_owned(),
            };
            out.push(comment);
            // Text och bildtext ska vara sökbara även när bilden saknas.
            out.extend(caption);
            out.extend(text);
        }
    }
    out.join("\n")
}

/// Renderar hela `.md`-filen. `images` ska ha ett element per bildblock, i ordning.
pub fn render(
    doc: &ConvertedDocument,
    meta: &DocMeta<'_>,
    images: &[RenderedImage],
    norm: &NormalizeConfig,
) -> String {
    let mut out = frontmatter(doc, meta, &asset_ids(images));
    out.push('\n');
    out.push_str(&source_line(doc, meta, norm));
    out.push('\n');

    let mut chunks: Vec<String> = Vec::new();
    let mut image_iter = images.iter();
    let mut ordinal = 0usize;
    for block in &doc.blocks {
        let chunk = match block {
            Block::Loc(loc) => Some(loc_marker(loc)),
            Block::Heading { level, text: t } => {
                let t = neutralize_markers(&one_line(&text::paragraph(t, norm)));
                (!t.is_empty())
                    .then(|| format!("{} {t}", "#".repeat(usize::from((*level).clamp(1, 6)))))
            }
            Block::Paragraph(t) | Block::Note(t) => {
                let t = neutralize_markers(&text::paragraph(t, norm));
                (!t.is_empty()).then_some(t)
            }
            Block::List { ordered, items } => {
                let lines: Vec<String> = items
                    .iter()
                    .map(|i| neutralize_markers(&one_line(&text::paragraph(i, norm))))
                    .filter(|i| !i.is_empty())
                    .enumerate()
                    .map(|(n, i)| {
                        if *ordered {
                            format!("{}. {i}", n + 1)
                        } else {
                            format!("- {i}")
                        }
                    })
                    .collect();
                (!lines.is_empty()).then(|| lines.join("\n"))
            }
            Block::Table { rows, header } => render_table(rows, *header, norm),
            Block::Code(c) => Some(render_code(c, norm)),
            Block::Image(img) => {
                ordinal += 1;
                Some(render_image(
                    img,
                    ordinal,
                    image_iter.next(),
                    meta.md_path,
                    norm,
                ))
            }
        };
        chunks.extend(chunk);
    }

    if chunks.is_empty() || matches!(doc.status, DocStatus::Unsupported | DocStatus::Failed) {
        chunks.insert(0, explanation(doc));
    }
    for c in chunks {
        out.push('\n');
        out.push_str(&c);
        out.push('\n');
    }
    out
}

/// Den förklarande raden för `unsupported`/`failed` (eller ett tomt dokument).
fn explanation(doc: &ConvertedDocument) -> String {
    let reason = doc
        .status_reason
        .as_deref()
        .map(|r| neutralize_markers(&one_line(r)))
        .map(|r| r.trim_end_matches('.').to_owned());
    match (doc.status, reason) {
        (DocStatus::Unsupported, Some(r)) => format!("Innehållet har inte konverterats: {r}."),
        (DocStatus::Unsupported, None) => "Innehållet har inte konverterats.".to_owned(),
        (DocStatus::Failed, Some(r)) => format!("Konverteringen misslyckades: {r}."),
        (DocStatus::Failed, None) => "Konverteringen misslyckades.".to_owned(),
        (_, _) if doc.route == Route::Unsupported => "Innehållet har inte konverterats.".to_owned(),
        (_, _) => "Dokumentet innehåller ingen text.".to_owned(),
    }
}

/// Skriver `.md` atomiskt till `dst/md_path` och returnerar dess SHA-256.
pub fn write(dst: &Path, md_path: &str, content: &str) -> std::io::Result<String> {
    fsio::write_atomic(&dst.join(md_path), content.as_bytes())?;
    Ok(fsio::sha256_hex(content.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Counts, ImageData};
    use std::collections::BTreeMap;

    fn id() -> Id {
        Id::parse("3fq7k2m9x4hd8nwr1c6vbt0yza").unwrap()
    }

    fn meta<'a>(id: &'a Id, url: Option<&'a str>, md: &'a str) -> DocMeta<'a> {
        DocMeta {
            id,
            source_path: "avtal/Avtal 2024 – leverantör.pdf",
            source_url: url,
            md_path: md,
            source_size: 1234,
            source_mtime: "2026-11-02T08:12:00Z",
            source_sha256: "ab",
            converted_at: "2026-12-10T10:00:00Z",
            collides_with: None,
        }
    }

    fn doc(blocks: Vec<Block>) -> ConvertedDocument {
        ConvertedDocument {
            filetype: "pdf".into(),
            route: Route::Native,
            backend: "rs".into(),
            status: DocStatus::Ok,
            status_reason: None,
            counts: Counts {
                pages: Some(12),
                ..Counts::default()
            },
            title: None,
            blocks,
            versions: BTreeMap::from([("docling".into(), "2.100.1".into())]),
            ocr_pages: Vec::new(),
        }
    }

    #[test]
    fn fr04_source_line_formats() {
        let i = id();
        let norm = NormalizeConfig::default();
        let url = "file://srv/p/avtal/Avtal%202024%20%E2%80%93%20leverant%C3%B6r.pdf";
        let m = meta(&i, Some(url), "avtal/x.pdf.md");
        assert_eq!(
            source_line(&doc(vec![]), &m, &norm),
            format!(
                "> Källa: [Avtal 2024 – leverantör.pdf](<{url}>) · PDF · 12 sidor · ändrad 2026-11-02 · konverterad 2026-12-10"
            )
        );
        let m = meta(&i, None, "avtal/x.pdf.md");
        let mut d = doc(vec![]);
        d.filetype = "pptx".into();
        d.counts = Counts {
            slides: Some(1),
            ..Counts::default()
        };
        assert_eq!(
            source_line(&d, &m, &norm),
            "> Källa: [Avtal 2024 – leverantör.pdf](<avtal/Avtal 2024 – leverantör.pdf>) · PPTX · 1 bild · ändrad 2026-11-02 · konverterad 2026-12-10"
        );
    }

    #[test]
    fn fr03_markers_tables_images() {
        let i = id();
        let norm = NormalizeConfig::default();
        let m = meta(&i, None, "avtal/sub/x.pdf.md");
        let img = |caption: Option<&str>| {
            Block::Image(ImageBlock {
                data: ImageData {
                    bytes: vec![],
                    mime: String::new(),
                },
                caption: caption.map(str::to_owned),
                text: Some("Styrgrupp\n\nProjektledare".into()),
                classification: None,
            })
        };
        let d = doc(vec![
            Block::Loc(Location::Page(3)),
            Block::Heading {
                level: 9,
                text: "Rubrik".into(),
            },
            Block::Paragraph("rad ett\nrad två".into()),
            Block::Table {
                rows: vec![vec!["a|b".into(), "c".into()], vec!["rad\nbrytning".into()]],
                header: true,
            },
            Block::Loc(Location::Sheet("Budget \"2025\"".into())),
            img(Some("Figur 1")),
            img(None),
            Block::List {
                ordered: true,
                items: vec!["x".into(), "y".into()],
            },
        ]);
        let asset = Id::parse("w2h9c4r7m1x0kq5ndz8vbt3sfa").unwrap();
        let images = vec![
            RenderedImage::Linked {
                id: asset,
                target: asset.asset_path("svg"),
            },
            RenderedImage::Skipped("bilden är 16×16 px -- för liten".into()),
        ];
        let md = render(&d, &m, &images, &norm);
        let body = md.split("\n---\n").nth(1).unwrap();
        let expected = "
> Källa: [Avtal 2024 – leverantör.pdf](<avtal/Avtal 2024 – leverantör.pdf>) · PDF · 12 sidor · ändrad 2026-11-02 · konverterad 2026-12-10

<!-- docmirror:loc page=3 -->

###### Rubrik

rad ett rad två

| a\\|b | c |
| --- | --- |
| rad brytning |  |

<!-- docmirror:loc sheet=\"Budget \\\"2025\\\"\" -->

![Figur 1](../../_assets/w2/w2h9c4r7m1x0kq5ndz8vbt3sfa.svg)
<!-- docmirror:image-text w2h9c4r7m1x0kq5ndz8vbt3sfa -->
Styrgrupp
Projektledare
<!-- /docmirror:image-text -->

<!-- docmirror:image-skipped bilden är 16×16 px - - för liten -->
Styrgrupp
Projektledare

1. x
2. y
";
        assert_eq!(body, expected);
        assert!(md.contains("assets:\n  - \"w2h9c4r7m1x0kq5ndz8vbt3sfa\"\n"));
    }

    #[test]
    fn fr11_alt_text_is_caption_or_ordinal_and_image_text_is_cleaned() {
        let i = id();
        let norm = NormalizeConfig::default();
        let m = meta(&i, None, "x.pptx.md");
        let img = |caption: Option<&str>, text: &str| {
            Block::Image(ImageBlock {
                data: ImageData {
                    bytes: vec![],
                    mime: String::new(),
                },
                caption: caption.map(str::to_owned),
                text: Some(text.to_owned()),
                classification: None,
            })
        };
        let d = doc(vec![
            img(None, "ikon"),
            img(Some("Figur 2: Schema"), "a"),
            img(
                None,
                "| Styrgrupp\n\n\nProjektledare |\n|\n  | Arbetsgrupp IT | Arbetsgrupp Juridik |  \n",
            ),
        ]);
        let a = Id::parse("w2h9c4r7m1x0kq5ndz8vbt3sfa").unwrap();
        let b = Id::parse("k8d2p0s7wn3xe5hg9r1fqv4cmb").unwrap();
        let images = vec![
            RenderedImage::Skipped("liten".into()),
            RenderedImage::Linked {
                id: a,
                target: a.asset_path("png"),
            },
            RenderedImage::Linked {
                id: b,
                target: b.asset_path("svg"),
            },
        ];
        let md = render(&d, &m, &images, &norm);
        assert!(
            md.contains("![Figur 2: Schema](_assets/w2/w2h9c4r7m1x0kq5ndz8vbt3sfa.png)"),
            "{md}"
        );
        // Tredje bilden i dokumentet (även den överhoppade räknas), aldrig filnamnet.
        assert!(
            md.contains("![Bild 3](_assets/k8/k8d2p0s7wn3xe5hg9r1fqv4cmb.svg)\n"),
            "{md}"
        );
        assert!(!md.contains("![k8d2"), "{md}");
        assert!(md.contains(
            "<!-- docmirror:image-text k8d2p0s7wn3xe5hg9r1fqv4cmb -->\nStyrgrupp\nProjektledare\nArbetsgrupp IT | Arbetsgrupp Juridik\n<!-- /docmirror:image-text -->"
        ), "{md}");
    }

    /// Granskningsfix 12: text i en kommentar får aldrig innehålla `--` (och därmed inte
    /// `-->` eller `--!>`), oavsett hur många bindestreck som står i följd.
    #[test]
    fn review_12_comment_text_never_contains_double_hyphen() {
        for s in [
            "--->", "-->", "<!--", "a----b", "x --!> y", "-", "--", "---",
        ] {
            let t = comment_text(s);
            assert!(!t.contains("--"), "{s:?} -> {t:?}");
            assert!(!t.contains("-->"), "{s:?} -> {t:?}");
        }
        assert_eq!(comment_text("--->"), "- - ->");
        let i = id();
        let m = meta(&i, None, "x.pdf.md");
        let img = Block::Image(ImageBlock {
            data: ImageData {
                bytes: vec![],
                mime: String::new(),
            },
            caption: None,
            text: None,
            classification: None,
        });
        let md = render(
            &doc(vec![img]),
            &m,
            &[RenderedImage::Failed("trasig ---> <!-- x".into())],
            &NormalizeConfig::default(),
        );
        let line = md
            .lines()
            .find(|l| l.starts_with("<!-- docmirror:image-failed"))
            .unwrap();
        // Exakt en kommentar som avslutas i radens slut.
        assert_eq!(line.matches("-->").count(), 1, "{line}");
        assert!(line.ends_with(" -->"), "{line}");
    }

    /// Granskningsfix 13: källtext som ser ut som våra markörer neutraliseras i allt
    /// innehåll, så att en konsument aldrig tar den för en markör.
    #[test]
    fn review_13_marker_lookalikes_in_content_are_neutralized() {
        assert_eq!(
            neutralize_markers("<!-- docmirror:loc page=9 -->"),
            "&lt;!-- docmirror:loc page=9 -->"
        );
        assert_eq!(
            neutralize_markers("a <!--/DocMirror:image-text --> b <!-- vanlig -->"),
            "a &lt;!--/DocMirror:image-text --> b <!-- vanlig -->"
        );
        let i = id();
        let norm = NormalizeConfig::default();
        let m = meta(&i, None, "x.pdf.md");
        let fake = "<!-- docmirror:loc page=99 -->";
        let d = doc(vec![
            Block::Loc(Location::Page(1)),
            Block::Heading {
                level: 1,
                text: fake.into(),
            },
            Block::Paragraph(fake.into()),
            Block::List {
                ordered: false,
                items: vec![fake.into()],
            },
            Block::Table {
                rows: vec![vec![fake.into()]],
                header: true,
            },
            Block::Code(format!("{fake}\n<!-- /docmirror:image-text -->")),
            Block::Image(ImageBlock {
                data: ImageData {
                    bytes: vec![],
                    mime: String::new(),
                },
                caption: Some(fake.into()),
                text: Some(format!("{fake}\n<!-- /docmirror:image-text -->")),
                classification: None,
            }),
        ]);
        let a = Id::parse("w2h9c4r7m1x0kq5ndz8vbt3sfa").unwrap();
        let md = render(
            &d,
            &m,
            &[RenderedImage::Linked {
                id: a,
                target: a.asset_path("png"),
            }],
            &norm,
        );
        let body = md.split("\n---\n").nth(1).unwrap();
        let markers: Vec<&str> = body
            .lines()
            .map(str::trim)
            .filter(|l| l.starts_with("<!-- docmirror:") || l.starts_with("<!-- /docmirror:"))
            .collect();
        assert_eq!(
            markers,
            [
                "<!-- docmirror:loc page=1 -->",
                "<!-- docmirror:image-text w2h9c4r7m1x0kq5ndz8vbt3sfa -->",
                "<!-- /docmirror:image-text -->"
            ],
            "{md}"
        );
        assert!(body.contains("&lt;!-- docmirror:loc page=99 -->"));
        // Konsumenten (sök- och spårbarhetstestet) hittar fortfarande rätt läge.
        let lines: Vec<&str> = body.lines().collect();
        let hit = lines.iter().position(|l| l.contains("page=99")).unwrap();
        let loc = lines[..hit]
            .iter()
            .rev()
            .find_map(|l| crate::evaluate::questions::Loc::from_marker_line(l));
        assert_eq!(loc, Some(crate::evaluate::questions::Loc::new("page", "1")));
    }

    #[test]
    fn fr03_yaml_escaping() {
        assert_eq!(yaml_str("a\"b\\c\nd\u{1}"), "\"a\\\"b\\\\c\\nd\\u0001\"");
        assert_eq!(yaml_str("å: #x"), "\"å: #x\"");
    }

    #[test]
    fn fr03_unsupported_has_explanation_line() {
        let i = id();
        let m = meta(&i, None, "x.zip.md");
        let d = ConvertedDocument::unsupported("zip", "arkiv stöds inte.");
        let md = render(&d, &m, &[], &NormalizeConfig::default());
        assert!(md.contains("route: null\n"));
        assert!(md.contains("status: \"unsupported\"\n"));
        assert!(md.ends_with("\nInnehållet har inte konverterats: arkiv stöds inte.\n"));
    }
}
