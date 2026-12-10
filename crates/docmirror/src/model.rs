//! Mellanmodellen: ett konverterat dokument, oberoende av vilken konverterare
//! (Docling native, VLM, unsupported eller testmock) som tog fram det.
//!
//! Alla konverterare (`converters`) returnerar ett [`ConvertedDocument`]; `writer`
//! renderar det till Markdown och `pipeline` skickar bilderna genom bildflödet
//! (`images`). Modellen är medvetet platt: en lista block i dokumentordning, där
//! lägesmarkörer ([`Block::Loc`]) är egna block. Ett block utan föregående markör har
//! inget läge (t.ex. DOCX och HTML); ett block ärver alltid närmaste markör ovanför.
//!
//! Regler för konverterare:
//! - Text lämnas som den kom från källan; normaliseringen (`text::normalize`) görs av
//!   `writer`, så att den kan stängas av per regel.
//! - [`Block::Loc`] läggs in när läget ändras (ny sida, bild eller blad), inte före
//!   varje block.
//! - Bilder bär sina råa byte ([`ImageData`]); `pipeline` avgör tröskel, dedup,
//!   klassificering och lagring och ger `writer` den slutliga länken.
//! - `status`/`status_reason` gäller konverteringen; `pipeline` kan sänka `ok` till
//!   `partial` om en bild inte kunde lagras.

use std::collections::BTreeMap;

pub use crate::index::DocStatus;

/// Konverteringsväg.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Route {
    /// Doclings inbyggda tolkning (Office, HTML, MD, CSV, PDF med textlager, bilder med OCR).
    Native,
    /// Granite Docling V2 via Docling (skannade PDF:er m.m.).
    Vlm,
    /// Formatet stöds inte; ingen konvertering.
    Unsupported,
}

impl Route {
    /// Motsvarande väg i indexet (`None` för `unsupported`).
    pub fn to_index(self) -> Option<crate::index::Route> {
        match self {
            Route::Native => Some(crate::index::Route::Native),
            Route::Vlm => Some(crate::index::Route::Vlm),
            Route::Unsupported => None,
        }
    }

    /// Namnet som det skrivs i loggar.
    pub fn as_str(self) -> &'static str {
        match self {
            Route::Native => "native",
            Route::Vlm => "vlm",
            Route::Unsupported => "unsupported",
        }
    }
}

/// Antal sidor, bilder (PPTX) och blad (XLSX) där formatet har sådana.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    /// Sidor (PDF, skannat, TIFF).
    pub pages: Option<u32>,
    /// Bilder i en presentation.
    pub slides: Option<u32>,
    /// Blad i en kalkylbok.
    pub sheets: Option<u32>,
}

/// Ett konverterat dokument.
#[derive(Debug, Clone, PartialEq)]
pub struct ConvertedDocument {
    /// Filtyp, t.ex. `pdf`, `docx`, `png` (från `router`).
    pub filetype: String,
    /// Vägen som faktiskt användes.
    pub route: Route,
    /// Backend, t.ex. `rs`/`py` för Docling; tom sträng om ingen (unsupported).
    pub backend: String,
    /// Status för konverteringen.
    pub status: DocStatus,
    /// Orsak vid `partial`, `unsupported` och `failed` (svenska, visas i `.md`).
    pub status_reason: Option<String>,
    /// Sidor/bilder/blad.
    pub counts: Counts,
    /// Dokumentets titel, om källan har en.
    pub title: Option<String>,
    /// Innehållet i dokumentordning.
    pub blocks: Vec<Block>,
    /// Verktygs- och modellversioner, t.ex. `docling` → `2.100.1`.
    pub versions: BTreeMap<String, String>,
    /// Sidor utan textlager som konverteraren OCR:ade (Docling: `ocr_score` satt).
    /// Text på de sidorna räknas inte som textlager vid omroutning till VLM.
    pub ocr_pages: Vec<u32>,
}

impl ConvertedDocument {
    /// Ett dokument utan innehåll med given status och orsak.
    pub fn empty(filetype: &str, route: Route, status: DocStatus, reason: Option<String>) -> Self {
        Self {
            filetype: filetype.to_owned(),
            route,
            backend: String::new(),
            status,
            status_reason: reason,
            counts: Counts::default(),
            title: None,
            blocks: Vec::new(),
            versions: BTreeMap::new(),
            ocr_pages: Vec::new(),
        }
    }

    /// Ett `unsupported`-dokument.
    pub fn unsupported(filetype: &str, reason: impl Into<String>) -> Self {
        Self::empty(
            filetype,
            Route::Unsupported,
            DocStatus::Unsupported,
            Some(reason.into()),
        )
    }

    /// Ett `failed`-dokument (konverteringen misslyckades; körningen fortsätter).
    pub fn failed(filetype: &str, route: Route, reason: impl Into<String>) -> Self {
        Self::empty(filetype, route, DocStatus::Failed, Some(reason.into()))
    }

    /// Bildblocken i dokumentordning.
    pub fn images(&self) -> impl Iterator<Item = &ImageBlock> {
        self.blocks.iter().filter_map(|b| match b {
            Block::Image(img) => Some(img),
            _ => None,
        })
    }
}

/// Läge i källan (blir `<!-- docmirror:loc … -->`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    /// Sida (från 1).
    Page(u32),
    /// Bild i en presentation (från 1).
    Slide(u32),
    /// Blad i en kalkylbok (namnet).
    Sheet(String),
    /// Del av ett sammansatt dokument, t.ex. en bilaga.
    Part(String),
}

/// Ett block i dokumentet.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// Lägesmarkör; gäller allt som följer till nästa markör.
    Loc(Location),
    /// Rubrik, nivå 1–6.
    Heading {
        /// Nivå (begränsas till 1–6 vid rendering).
        level: u8,
        /// Text.
        text: String,
    },
    /// Ett stycke (blir en rad).
    Paragraph(String),
    /// Punkt- eller numrerad lista.
    List {
        /// Numrerad lista.
        ordered: bool,
        /// Punkterna.
        items: Vec<String>,
    },
    /// Tabell; raderna kan ha olika längd (fylls ut vid rendering).
    Table {
        /// Rader med celler.
        rows: Vec<Vec<String>>,
        /// Första raden är rubrikrad.
        header: bool,
    },
    /// Kod/förformaterad text.
    Code(String),
    /// Bild med eventuell bildtext.
    Image(ImageBlock),
    /// Förklarande rad (t.ex. varför något saknas).
    Note(String),
}

/// En bild i dokumentet.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageBlock {
    /// Bildens byte och angiven MIME-typ.
    pub data: ImageData,
    /// Bildtext/figurtext från källan.
    pub caption: Option<String>,
    /// Text i bilden (OCR/VLM), blir ett `docmirror:image-text`-block.
    pub text: Option<String>,
    /// Klass från backenden (t.ex. Doclings bildklassificering), om någon.
    pub classification: Option<Classification>,
}

/// En bildklass från backenden (Doclings DocumentFigureClassifier: 26 klasser, t.ex.
/// `flow_chart`, `photograph`). Tolkas av [`crate::images::classify`].
#[derive(Debug, Clone, PartialEq)]
pub struct Classification {
    /// Klassnamnet, t.ex. `flow_chart`.
    pub class: String,
    /// Konfidens 0–1, om backenden anger den.
    pub confidence: Option<f64>,
}

impl Classification {
    /// En klass utan konfidens.
    pub fn new(class: impl Into<String>) -> Self {
        Self {
            class: class.into(),
            confidence: None,
        }
    }
}

/// Råa bildbyte som konverteraren levererade dem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageData {
    /// Byte, orörda.
    pub bytes: Vec<u8>,
    /// MIME-typ som källan angav (kan vara fel; formatet bestäms från innehållet).
    pub mime: String,
}
