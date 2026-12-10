//! DoclingDocument → [`model`](crate::model)-block (FR-05, FR-11).
//!
//! **Läsordning:** `body.children` gås igenom rekursivt och referenserna (`#/texts/N`,
//! `#/tables/N`, `#/pictures/N`, `#/groups/N`) löses upp. Barn till ett element (t.ex.
//! text under en rubrik i DOCX/HTML) kommer direkt efter elementet.
//!
//! **Etiketter:**
//!
//! | Docling | Block |
//! |---|---|
//! | `title` | rubrik nivå 1 (första blir dokumentets titel) |
//! | `section_header` (nivå *n*) | rubrik nivå *n*+1 (som Doclings egen Markdown) |
//! | `text`, `paragraph`, `footnote`, `formula`, `reference`, övriga | stycke |
//! | `list_item` i grupp `list`/`ordered_list` | en lista per grupp (nästlade listor plattas ut) |
//! | `caption` som en bild/tabell pekar på | bildtext till bilden, stycke före tabellen; upprepas inte |
//! | `code` | kod |
//! | `page_header`, `page_footer` | hoppas över (`docling.skip_page_furniture`) |
//! | innehållslager `furniture` | hoppas över (t.ex. HTML-`<title>` som också står i `body`) |
//! | grupp `inline` | ett stycke |
//!
//! **Tabeller** byggs ur `data.grid`; första raden är rubrikrad om någon av dess celler
//! har `column_header`.
//!
//! **Bilder:** `image.uri` (data-URI, base64) avkodas till [`ImageData`];
//! `meta.description.text` blir bildens text, och saknas den används texten i bildens
//! barn (text som Docling hittat inne i bilden). `captions[]` blir bildtext och
//! `meta.classification.predictions[0].class_name` klass. Utan bilddata (t.ex.
//! `images=placeholder`) skrivs bildtext och text som stycken.
//!
//! **Lägen:** `prov[0].page_no` ger `page=` (PDF, TIFF, bilder) eller `slide=` (PPTX);
//! en markör läggs in när läget ändras. XLSX: grupper med etiketten `sheet` ger
//! `sheet="<namn>"`. DOCX, HTML, MD och CSV får inga markörer (DOCX har ingen
//! proveniens). Element utan proveniens ärver föregående markör.

use std::collections::HashSet;

use super::schema::{DoclingDocument, PictureItem, Prov, Ref, TableItem, Target, TextItem};
use crate::model::{Block, Classification, Counts, ImageBlock, ImageData, Location};

/// Inställningar för mappningen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapOptions {
    /// Hoppa över `page_header`/`page_footer`.
    pub skip_page_furniture: bool,
}

impl Default for MapOptions {
    fn default() -> Self {
        Self {
            skip_page_furniture: true,
        }
    }
}

/// Resultatet av mappningen.
#[derive(Debug, Clone, PartialEq)]
pub struct Mapped {
    /// Block i dokumentordning.
    pub blocks: Vec<Block>,
    /// Sidor/bilder/blad.
    pub counts: Counts,
    /// Första `title`.
    pub title: Option<String>,
    /// Sidor som Docling OCR:ade (saknade textlager), stigande.
    pub ocr_pages: Vec<u32>,
}

/// Vilket slags lägesmarkör filtypen får.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LocKind {
    Page,
    Slide,
    Sheet,
    None,
}

fn loc_kind(filetype: &str) -> LocKind {
    match filetype {
        "pdf" | "tiff" | "png" | "jpeg" | "bmp" | "webp" | "gif" => LocKind::Page,
        "pptx" => LocKind::Slide,
        "xlsx" => LocKind::Sheet,
        _ => LocKind::None,
    }
}

/// Mappar ett DoclingDocument för en källfil av typen `filetype`.
pub fn map_document(doc: &DoclingDocument, filetype: &str, opts: &MapOptions) -> Mapped {
    let mut m = Mapper::new(doc, loc_kind(filetype), opts);
    m.walk(&doc.body.children, 0);
    let counts = counts(doc, filetype);
    Mapped {
        blocks: m.blocks,
        counts,
        title: m.title,
        ocr_pages: ocr_pages(doc),
    }
}

/// Sidor med `confidence.pages[n].ocr_score` satt: Docling hittade inget textlager och
/// körde OCR (`text_layer_only=auto`). Används av `router::refine_route`.
pub fn ocr_pages(doc: &DoclingDocument) -> Vec<u32> {
    let mut pages: Vec<u32> = doc
        .confidence
        .iter()
        .flat_map(|c| c.pages.iter())
        .filter(|(_, p)| p.ocr_score.is_some())
        .filter_map(|(n, _)| n.parse().ok())
        .collect();
    pages.sort_unstable();
    pages
}

fn counts(doc: &DoclingDocument, filetype: &str) -> Counts {
    let max_page = doc
        .texts
        .iter()
        .flat_map(|t| t.prov.first())
        .chain(doc.tables.iter().flat_map(|t| t.prov.first()))
        .chain(doc.pictures.iter().flat_map(|p| p.prov.first()))
        .map(|p| p.page_no)
        .max()
        .unwrap_or(0);
    let pages = u32::try_from(doc.pages.len())
        .unwrap_or(u32::MAX)
        .max(max_page);
    let mut c = Counts::default();
    match filetype {
        "pdf" | "tiff" => c.pages = Some(pages),
        "pptx" => c.slides = Some(pages),
        "xlsx" => {
            let sheets = doc.groups.iter().filter(|g| g.label == "sheet").count();
            c.sheets = Some(if sheets > 0 {
                u32::try_from(sheets).unwrap_or(u32::MAX)
            } else {
                pages
            });
        }
        _ => {}
    }
    c
}

/// All text i läsordning, en rad per element (för fristående bilder, där all text
/// kommer från OCR av bilden). Tabeller blir en rad per tabellrad.
pub fn all_text(doc: &DoclingDocument, opts: &MapOptions) -> String {
    let mapped = map_document(doc, "", opts);
    let mut lines: Vec<String> = Vec::new();
    for b in mapped.blocks {
        match b {
            Block::Heading { text, .. } | Block::Paragraph(text) | Block::Code(text) => {
                lines.push(text)
            }
            Block::Note(text) => lines.push(text),
            Block::List { items, .. } => lines.extend(items),
            Block::Table { rows, .. } => {
                lines.extend(rows.into_iter().map(|r| {
                    r.into_iter()
                        .filter(|c| !c.trim().is_empty())
                        .collect::<Vec<_>>()
                        .join(" ")
                }));
            }
            Block::Image(img) => {
                lines.extend(img.caption);
                lines.extend(img.text);
            }
            Block::Loc(_) => {}
        }
    }
    lines
        .iter()
        .flat_map(|l| l.lines())
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Första bildens klass, om Docling klassificerade någon bild.
pub fn first_classification(doc: &DoclingDocument) -> Option<Classification> {
    doc.pictures.iter().find_map(classification)
}

fn classification(p: &PictureItem) -> Option<Classification> {
    p.meta
        .as_ref()?
        .classification
        .as_ref()?
        .predictions
        .first()
        .filter(|pr| !pr.class_name.is_empty())
        .map(|pr| Classification {
            class: pr.class_name.clone(),
            confidence: pr.confidence,
        })
}

/// Största rekursionsdjup (skydd mot cykler i trasiga dokument).
const MAX_DEPTH: usize = 64;

struct Mapper<'a> {
    doc: &'a DoclingDocument,
    kind: LocKind,
    opts: &'a MapOptions,
    blocks: Vec<Block>,
    current: Option<Location>,
    title: Option<String>,
    /// Texter som hör till en bild eller tabell (bildtext, fotnot).
    attached: HashSet<usize>,
    /// Element som redan skrivits (varje element skrivs högst en gång).
    seen: HashSet<(u8, usize)>,
}

impl<'a> Mapper<'a> {
    fn new(doc: &'a DoclingDocument, kind: LocKind, opts: &'a MapOptions) -> Self {
        let mut attached = HashSet::new();
        let text_ix = |r: &Ref| match r.target() {
            Target::Text(i) => Some(i),
            _ => None,
        };
        for t in &doc.tables {
            attached.extend(t.captions.iter().chain(&t.footnotes).filter_map(text_ix));
        }
        for p in &doc.pictures {
            attached.extend(p.captions.iter().filter_map(text_ix));
        }
        Self {
            doc,
            kind,
            opts,
            blocks: Vec::new(),
            current: None,
            title: None,
            attached,
            seen: HashSet::new(),
        }
    }

    fn first_visit(&mut self, kind: u8, i: usize) -> bool {
        self.seen.insert((kind, i))
    }

    fn set_loc(&mut self, prov: &[Prov]) {
        let Some(page) = prov.first().map(|p| p.page_no).filter(|n| *n > 0) else {
            return;
        };
        let loc = match self.kind {
            LocKind::Page => Location::Page(page),
            LocKind::Slide => Location::Slide(page),
            LocKind::Sheet | LocKind::None => return,
        };
        self.push_loc(loc);
    }

    fn push_loc(&mut self, loc: Location) {
        if self.current.as_ref() != Some(&loc) {
            self.blocks.push(Block::Loc(loc.clone()));
            self.current = Some(loc);
        }
    }

    fn skipped_layer(&self, layer: Option<&String>) -> bool {
        layer.is_some_and(|l| l == "furniture")
    }

    fn skipped_text(&self, t: &TextItem) -> bool {
        self.skipped_layer(t.content_layer.as_ref())
            || (self.opts.skip_page_furniture
                && matches!(t.label.as_str(), "page_header" | "page_footer"))
    }

    fn text(&self, i: usize) -> Option<&'a TextItem> {
        self.doc.texts.get(i)
    }

    fn walk(&mut self, children: &[Ref], depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for r in children {
            match r.target() {
                Target::Text(i) => self.visit_text(i, depth),
                Target::Table(i) => self.visit_table(i, depth),
                Target::Picture(i) => self.visit_picture(i, depth),
                Target::Group(i) => self.visit_group(i, depth),
                Target::Other => {}
            }
        }
    }

    fn visit_text(&mut self, i: usize, depth: usize) {
        let Some(t) = self.text(i) else { return };
        if self.skipped_text(t) || self.attached.contains(&i) || !self.first_visit(0, i) {
            return;
        }
        let text = t.text.trim();
        if !text.is_empty() {
            self.set_loc(&t.prov);
            let block = match t.label.as_str() {
                "title" => {
                    if self.title.is_none() {
                        self.title = Some(text.to_owned());
                    }
                    Block::Heading {
                        level: 1,
                        text: text.to_owned(),
                    }
                }
                "section_header" => Block::Heading {
                    level: t.level.unwrap_or(1).saturating_add(1).clamp(1, 6),
                    text: text.to_owned(),
                },
                "code" => Block::Code(t.text.clone()),
                "list_item" => {
                    let ordered = t.enumerated.unwrap_or(false);
                    if let Some(Block::List { ordered: o, items }) = self.blocks.last_mut()
                        && *o == ordered
                    {
                        items.push(text.to_owned());
                        self.walk(&t.children, depth + 1);
                        return;
                    }
                    Block::List {
                        ordered,
                        items: vec![text.to_owned()],
                    }
                }
                _ => Block::Paragraph(text.to_owned()),
            };
            self.blocks.push(block);
        }
        self.walk(&t.children, depth + 1);
    }

    fn attached_texts(&mut self, refs: &[Ref]) -> Vec<String> {
        let doc = self.doc;
        refs.iter()
            .filter_map(|r| match r.target() {
                Target::Text(i) => doc.texts.get(i).map(|t| (i, t)),
                _ => None,
            })
            .filter(|(i, _)| self.seen.insert((0, *i)))
            .map(|(_, t)| t.text.trim().to_owned())
            .filter(|t| !t.is_empty())
            .collect()
    }

    fn visit_table(&mut self, i: usize, depth: usize) {
        let Some(t): Option<&'a TableItem> = self.doc.tables.get(i) else {
            return;
        };
        if self.skipped_layer(t.content_layer.as_ref()) || !self.first_visit(1, i) {
            return;
        }
        self.set_loc(&t.prov);
        for c in self.attached_texts(&t.captions) {
            self.blocks.push(Block::Paragraph(c));
        }
        let rows: Vec<Vec<String>> = t
            .data
            .grid
            .iter()
            .map(|row| row.iter().map(|c| c.text.trim().to_owned()).collect())
            .collect();
        if rows.iter().any(|r| r.iter().any(|c| !c.is_empty())) {
            let header = t
                .data
                .grid
                .first()
                .is_some_and(|r| r.iter().any(|c| c.column_header));
            self.blocks.push(Block::Table { rows, header });
        }
        for f in self.attached_texts(&t.footnotes) {
            self.blocks.push(Block::Paragraph(f));
        }
        self.walk(&t.children, depth + 1);
    }

    /// Texten i en bilds barn (rekursivt); markeras som skrivna.
    fn picture_child_text(&mut self, children: &[Ref], depth: usize, out: &mut Vec<String>) {
        if depth > MAX_DEPTH {
            return;
        }
        for r in children {
            match r.target() {
                Target::Text(i) => {
                    let Some(t) = self.text(i) else { continue };
                    if self.attached.contains(&i) || !self.first_visit(0, i) {
                        continue;
                    }
                    let s = t.text.trim();
                    if !s.is_empty() {
                        out.push(s.to_owned());
                    }
                    self.picture_child_text(&t.children, depth + 1, out);
                }
                Target::Group(g) => {
                    if let Some(group) = self.doc.groups.get(g)
                        && self.first_visit(3, g)
                    {
                        self.picture_child_text(&group.children, depth + 1, out);
                    }
                }
                Target::Table(_) | Target::Picture(_) | Target::Other => {}
            }
        }
    }

    fn visit_picture(&mut self, i: usize, depth: usize) {
        let Some(p): Option<&'a PictureItem> = self.doc.pictures.get(i) else {
            return;
        };
        if self.skipped_layer(p.content_layer.as_ref()) || !self.first_visit(2, i) {
            return;
        }
        self.set_loc(&p.prov);
        let caption = Some(self.attached_texts(&p.captions).join(" ")).filter(|c| !c.is_empty());
        let mut inner = Vec::new();
        self.picture_child_text(&p.children, depth + 1, &mut inner);
        let description = p
            .meta
            .as_ref()
            .and_then(|m| m.description.as_ref())
            .map(|d| d.text.trim().to_owned())
            .filter(|d| !d.is_empty());
        let text = description.or_else(|| Some(inner.join("\n")).filter(|t| !t.is_empty()));
        let data = p
            .image
            .as_ref()
            .and_then(|img| decode_data_uri(&img.uri).map(|(mime, bytes)| (img, mime, bytes)))
            .map(|(img, mime, bytes)| ImageData {
                bytes,
                mime: if mime.is_empty() {
                    img.mimetype.clone()
                } else {
                    mime
                },
            });
        match data {
            Some(data) => self.blocks.push(Block::Image(ImageBlock {
                data,
                caption,
                text,
                classification: classification(p),
            })),
            None => {
                self.blocks.extend(caption.map(Block::Paragraph));
                self.blocks.extend(text.map(Block::Paragraph));
            }
        }
        // Tabeller och bilder inne i bilden skrivs som vanligt.
        for r in &p.children {
            if matches!(r.target(), Target::Table(_) | Target::Picture(_)) {
                self.walk(std::slice::from_ref(r), depth + 1);
            }
        }
    }

    fn visit_group(&mut self, i: usize, depth: usize) {
        let Some(g) = self.doc.groups.get(i) else {
            return;
        };
        if self.skipped_layer(g.content_layer.as_ref()) || !self.first_visit(3, i) {
            return;
        }
        match g.label.as_str() {
            "list" | "ordered_list" => {
                self.visit_list(g.label == "ordered_list", &g.children, depth)
            }
            "sheet" if self.kind == LocKind::Sheet => {
                let name = if g.name.is_empty() {
                    format!("Blad {}", i + 1)
                } else {
                    g.name.clone()
                };
                self.push_loc(Location::Sheet(name));
                self.walk(&g.children, depth + 1);
            }
            "inline" => {
                let mut parts = Vec::new();
                let mut prov = None;
                for r in &g.children {
                    if let Target::Text(t) = r.target()
                        && let Some(item) = self.text(t)
                        && !self.skipped_text(item)
                        && self.first_visit(0, t)
                    {
                        prov = prov.or_else(|| item.prov.first().cloned());
                        let s = item.text.trim();
                        if !s.is_empty() {
                            parts.push(s.to_owned());
                        }
                    } else {
                        self.walk(std::slice::from_ref(r), depth + 1);
                    }
                }
                if let Some(p) = prov {
                    self.set_loc(&[p]);
                }
                if !parts.is_empty() {
                    self.blocks.push(Block::Paragraph(parts.join(" ")));
                }
            }
            _ => self.walk(&g.children, depth + 1),
        }
    }

    /// Listpunkter i en grupp (nästlade listor plattas ut i ordning).
    fn list_items(
        &mut self,
        children: &[Ref],
        depth: usize,
        items: &mut Vec<String>,
        prov: &mut Option<Prov>,
        ordered: &mut bool,
        rest: &mut Vec<Ref>,
    ) {
        if depth > MAX_DEPTH {
            return;
        }
        for r in children {
            match r.target() {
                Target::Text(i) => {
                    let Some(t) = self.text(i) else { continue };
                    if self.skipped_text(t) || self.attached.contains(&i) || !self.first_visit(0, i)
                    {
                        continue;
                    }
                    if prov.is_none() {
                        *prov = t.prov.first().cloned();
                        *ordered |= t.enumerated.unwrap_or(false);
                    }
                    let s = t.text.trim();
                    if !s.is_empty() {
                        items.push(s.to_owned());
                    }
                    self.list_items(&t.children, depth + 1, items, prov, ordered, rest);
                }
                Target::Group(g) => {
                    let Some(group) = self.doc.groups.get(g) else {
                        continue;
                    };
                    if self.first_visit(3, g) {
                        self.list_items(&group.children, depth + 1, items, prov, ordered, rest);
                    }
                }
                Target::Table(_) | Target::Picture(_) => rest.push(r.clone()),
                Target::Other => {}
            }
        }
    }

    fn visit_list(&mut self, ordered: bool, children: &[Ref], depth: usize) {
        let mut items = Vec::new();
        let mut prov = None;
        let mut ordered = ordered;
        let mut rest = Vec::new();
        self.list_items(
            children,
            depth + 1,
            &mut items,
            &mut prov,
            &mut ordered,
            &mut rest,
        );
        if let Some(p) = prov {
            self.set_loc(&[p]);
        }
        if !items.is_empty() {
            self.blocks.push(Block::List { ordered, items });
        }
        self.walk(&rest, depth + 1);
    }
}

/// Avkodar en `data:`-URI med base64 till (MIME-typ, byte).
pub fn decode_data_uri(uri: &str) -> Option<(String, Vec<u8>)> {
    let rest = uri.strip_prefix("data:")?;
    let (header, payload) = rest.split_once(',')?;
    let mut parts = header.split(';');
    let mime = parts.next().unwrap_or("").to_owned();
    if !parts.any(|p| p.eq_ignore_ascii_case("base64")) {
        return None;
    }
    Some((mime, decode_base64(payload)?))
}

/// Base64 (standardalfabetet, med eller utan utfyllnad; blanktecken ignoreras).
pub fn decode_base64(s: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    }
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let mut acc = 0u32;
    let mut bits = 0u32;
    for &c in s.as_bytes() {
        if c.is_ascii_whitespace() {
            continue;
        }
        if c == b'=' {
            break;
        }
        acc = (acc << 6) | val(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests;
