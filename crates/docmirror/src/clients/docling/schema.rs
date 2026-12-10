//! Den del av DoclingDocument (schema 1.x) som `docmirror` läser. Okända fält
//! ignoreras och alla fält har standardvärden, så att små schemaändringar inte bryter
//! tolkningen. Samma modell används för `rs` (rå JSON från `POST /v1/convert`) och `py`
//! (`document.json_content` från `POST /v1/convert/file`).
//!
//! `origin.mimetype` och `origin.binary_hash` läses avsiktligt inte: docling-rs anger
//! alltid `text/plain`, och hashen är ingen innehållshash (se `docs/steg0-docling-rs.md`).

use std::collections::BTreeMap;

use serde::Deserialize;

/// En referens `{"$ref": "#/texts/3"}`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Ref {
    /// JSON-pekaren.
    #[serde(rename = "$ref", default)]
    pub reference: String,
}

/// Vad en referens pekar på.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// `#/texts/N`
    Text(usize),
    /// `#/tables/N`
    Table(usize),
    /// `#/pictures/N`
    Picture(usize),
    /// `#/groups/N`
    Group(usize),
    /// `#/key_value_items/N`, `#/form_items/N`, `#/body` m.m. (läses inte).
    Other,
}

impl Ref {
    /// Tolkar pekaren.
    pub fn target(&self) -> Target {
        let mut parts = self.reference.trim_start_matches("#/").splitn(2, '/');
        let kind = parts.next().unwrap_or("");
        let Some(index) = parts.next().and_then(|n| n.parse::<usize>().ok()) else {
            return Target::Other;
        };
        match kind {
            "texts" => Target::Text(index),
            "tables" => Target::Table(index),
            "pictures" => Target::Picture(index),
            "groups" => Target::Group(index),
            _ => Target::Other,
        }
    }
}

/// Hela dokumentet.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct DoclingDocument {
    /// Schemats namn (`DoclingDocument`).
    pub schema_name: String,
    /// Schemaversion.
    pub version: String,
    /// Rotnoden för innehållet (läsordning).
    pub body: Node,
    /// Grupper (listor, blad, bilder i en presentation …).
    pub groups: Vec<Group>,
    /// Textelement.
    pub texts: Vec<TextItem>,
    /// Tabeller.
    pub tables: Vec<TableItem>,
    /// Bilder.
    pub pictures: Vec<PictureItem>,
    /// Sidor per sidnummer (som sträng).
    pub pages: BTreeMap<String, serde_json::Value>,
    /// Konfidens per sida; `ocr_score` är satt för sidor som Docling OCR:ade.
    pub confidence: Option<Confidence>,
}

/// Doclings konfidensrapport (`confidence`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Confidence {
    /// Per sidnummer (som sträng).
    pub pages: BTreeMap<String, PageConfidence>,
}

/// Konfidens för en sida.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PageConfidence {
    /// OCR-konfidens; `null` när sidan hade textlager och inte OCR:ades.
    pub ocr_score: Option<f64>,
}

/// En nod med barn (`body`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Node {
    /// Barnen i läsordning.
    pub children: Vec<Ref>,
}

/// Proveniens: var elementet står i källan.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Prov {
    /// Sidnummer (1-baserat); för PPTX bildnummer, för XLSX bladnummer.
    pub page_no: u32,
}

/// En grupp.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Group {
    /// Barnen.
    pub children: Vec<Ref>,
    /// `list`, `ordered_list`, `sheet`, `chapter`, `section`, `inline`, …
    pub label: String,
    /// Namn (för `sheet` bladnamnet).
    pub name: String,
    /// Innehållslager (`body`/`furniture`).
    pub content_layer: Option<String>,
}

/// Ett textelement.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct TextItem {
    /// Barnen (t.ex. text under en rubrik i DOCX).
    pub children: Vec<Ref>,
    /// `title`, `section_header`, `text`, `paragraph`, `list_item`, `caption`, `code`,
    /// `formula`, `footnote`, `page_header`, `page_footer`, …
    pub label: String,
    /// Innehållslager (`body`/`furniture`).
    pub content_layer: Option<String>,
    /// Proveniens.
    pub prov: Vec<Prov>,
    /// Texten.
    pub text: String,
    /// Rubriknivå (`section_header`).
    pub level: Option<u8>,
    /// Numrerad listpunkt.
    pub enumerated: Option<bool>,
}

/// En tabell.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct TableItem {
    /// Barnen.
    pub children: Vec<Ref>,
    /// Innehållslager.
    pub content_layer: Option<String>,
    /// Proveniens.
    pub prov: Vec<Prov>,
    /// Bildtexter (`caption`-texter).
    pub captions: Vec<Ref>,
    /// Fotnoter.
    pub footnotes: Vec<Ref>,
    /// Celldata.
    pub data: TableData,
}

/// Tabellens data.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct TableData {
    /// Rutnätet rad för rad (sammanslagna celler upprepas).
    pub grid: Vec<Vec<TableCell>>,
}

/// En tabellcell.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct TableCell {
    /// Text.
    pub text: String,
    /// Kolumnrubrik.
    pub column_header: bool,
}

/// En bild.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PictureItem {
    /// Barnen (text som hittats inne i bilden).
    pub children: Vec<Ref>,
    /// Innehållslager.
    pub content_layer: Option<String>,
    /// Proveniens.
    pub prov: Vec<Prov>,
    /// Bildtexter.
    pub captions: Vec<Ref>,
    /// Bilden (saknas med `images=placeholder`).
    pub image: Option<ImageRef>,
    /// Beskrivning (bild-OCR) och klassificering.
    pub meta: Option<PictureMeta>,
}

/// Inbäddad bild.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ImageRef {
    /// MIME-typ (i praktiken alltid `image/png`).
    pub mimetype: String,
    /// `data:`-URI.
    pub uri: String,
}

/// Metadata för en bild.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PictureMeta {
    /// Text i bilden (`do_picture_ocr`).
    pub description: Option<Description>,
    /// Klassificering (`do_picture_classification`).
    pub classification: Option<Classification>,
}

/// Beskrivning.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Description {
    /// Texten.
    pub text: String,
}

/// Klassificering.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Classification {
    /// Prediktioner, sorterade fallande på konfidens.
    pub predictions: Vec<Prediction>,
}

/// En prediktion.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Prediction {
    /// Klassnamn, t.ex. `flow_chart`.
    pub class_name: String,
    /// Konfidens 0–1 (saknas den räknas klassen som säker).
    pub confidence: Option<f64>,
}

/// Svar från Python-`docling-serve` (`POST /v1/convert/file`) och compat-routen.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ConvertDocumentResponse {
    /// Dokumentet.
    pub document: Option<ExportDocument>,
    /// `success`, `partial_success`, `skipped`, `failure`.
    pub status: String,
    /// Fel.
    pub errors: Vec<ErrorItem>,
}

/// Exporterat dokument i compat-svaret.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ExportDocument {
    /// DoclingDocument (med `to_formats=json`).
    pub json_content: Option<DoclingDocument>,
}

/// Ett fel i compat-svaret.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ErrorItem {
    /// Felmeddelandet.
    pub error_message: String,
}

/// Felbody från docling-rs: `{"error": "...", "detail": "..."}`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ErrorBody {
    /// Kort fel.
    pub error: String,
    /// Detaljer.
    pub detail: serde_json::Value,
}

impl ErrorBody {
    /// Läsbart meddelande.
    pub fn message(&self) -> String {
        let detail = match &self.detail {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Null => String::new(),
            other => other.to_string(),
        };
        if detail.is_empty() || detail == self.error {
            self.error.clone()
        } else if self.error.is_empty() {
            detail
        } else {
            format!("{}: {detail}", self.error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr08_ref_targets() {
        let r = |s: &str| Ref {
            reference: s.to_owned(),
        };
        assert_eq!(r("#/texts/12").target(), Target::Text(12));
        assert_eq!(r("#/tables/0").target(), Target::Table(0));
        assert_eq!(r("#/pictures/3").target(), Target::Picture(3));
        assert_eq!(r("#/groups/1").target(), Target::Group(1));
        assert_eq!(r("#/body").target(), Target::Other);
        assert_eq!(r("#/key_value_items/0").target(), Target::Other);
    }
}
