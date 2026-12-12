//! Sök- och spårbarhetstestet (FR-21): frågor i JSONL (`tests/fixtures/questions.jsonl`
//! eller verkliga frågor i piloten) körs mot ett befintligt `DST`.
//!
//! För varje fråga söks **alla** `.md` i `DST` (utom `_assets/`) igenom rad för rad, som
//! `rg -i -F` gör: en träff är en rad där alla sökord står (bokstavligt, skiftlägesokänsligt).
//! Träffen löses upp till källa och läge med samma regler som sökskillen ska använda
//! (`docs/kontrakt/utdata.md`):
//!
//! - källan är `source_path` (och `source_url`) i filens frontmatter;
//! - läget är den närmaste `<!-- docmirror:loc … -->`-markören ovanför raden (ingen
//!   markör = inget läge, t.ex. DOCX och HTML).
//!
//! Frågan räknas som besvarad när någon träff har förväntad källa (jämförd i NFC) och
//! förväntat läge. Annars klassas missen: sökorden hittades inte (på samma rad), bara i
//! fel källa, eller i rätt källa men på fel läge.
//!
//! Frontmatter tolkas för hand (som den skrivs av [`crate::writer`]), utan YAML-bibliotek.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;
use unicode_normalization::UnicodeNormalization;

use crate::fsio;
use crate::paths::{ASSETS_DIR, MD_EXTENSION};

/// Fel vid inläsning av frågor eller `DST`.
#[derive(Debug, Error)]
pub enum QuestionError {
    /// Filen kunde inte läsas.
    #[error("cannot read {path}: {source}")]
    Io {
        /// Sökvägen.
        path: PathBuf,
        /// Underliggande fel.
        source: std::io::Error,
    },
    /// En rad i frågefilen är ogiltig.
    #[error("{path}:{line}: invalid question: {reason}")]
    Parse {
        /// Frågefilen.
        path: PathBuf,
        /// Radnummer (från 1).
        line: usize,
        /// Orsak.
        reason: String,
    },
}

/// Ett läge: nyckel (`page`, `slide`, `sheet`, `part`) och värde som text (`3`,
/// `Budget 2025`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Loc {
    /// Nyckeln.
    pub key: String,
    /// Värdet (tal som decimaltext, strängar utan citattecken och escape).
    pub value: String,
}

impl Loc {
    /// Ett läge.
    pub fn new(key: &str, value: impl Into<String>) -> Self {
        Self {
            key: key.to_owned(),
            value: value.into(),
        }
    }

    /// Tolkar innehållet i en lägesmarkör: `page=3`, `sheet="Budget 2025"` (med `\"`
    /// och `\\` som escape).
    pub fn parse_marker_body(body: &str) -> Option<Self> {
        let (key, raw) = body.trim().split_once('=')?;
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_lowercase()) {
            return None;
        }
        let value = if let Some(inner) = raw.strip_prefix('"') {
            let inner = inner.strip_suffix('"')?;
            let mut out = String::with_capacity(inner.len());
            let mut chars = inner.chars();
            while let Some(c) = chars.next() {
                if c == '\\' {
                    out.push(chars.next()?);
                } else {
                    out.push(c);
                }
            }
            out.replace("--&gt;", "-->")
        } else {
            raw.to_owned()
        };
        Some(Self::new(key, value))
    }

    /// Läget ur en hel rad, om raden är en lägesmarkör (`<!-- docmirror:loc … -->`).
    pub fn from_marker_line(line: &str) -> Option<Self> {
        line.trim()
            .strip_prefix("<!-- docmirror:loc ")
            .and_then(|l| l.strip_suffix("-->"))
            .and_then(Self::parse_marker_body)
    }

    fn from_json(v: &serde_json::Value) -> Result<Option<Self>, String> {
        match v {
            serde_json::Value::Null => Ok(None),
            serde_json::Value::Object(o) if o.len() == 1 => {
                let Some((k, v)) = o.iter().next() else {
                    return Ok(None);
                };
                let value = match v {
                    serde_json::Value::String(s) => s.clone(),
                    serde_json::Value::Number(n) => n.to_string(),
                    other => return Err(format!("unsupported location value {other}")),
                };
                Ok(Some(Self::new(k, value)))
            }
            other => Err(format!(
                "expected_loc must be null or an object with one key, got {other}"
            )),
        }
    }
}

impl fmt::Display for Loc {
    /// Läget i klartext för en citering: `sida 3`, `bild 7`, `blad "Budget 2025"`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.key.as_str() {
            "page" => write!(f, "sida {}", self.value),
            "slide" => write!(f, "bild {}", self.value),
            "sheet" => write!(f, "blad \"{}\"", self.value),
            "part" => write!(f, "del \"{}\"", self.value),
            other => write!(f, "{other}={}", self.value),
        }
    }
}

/// En fråga i frågefilen.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    /// Id, t.ex. `q04`.
    pub id: String,
    /// Frågan i klartext.
    pub question: String,
    /// Sökord; alla ska stå på samma rad.
    pub keywords: Vec<String>,
    /// Förväntad källa relativt `SRC`.
    pub expected_source: String,
    /// Förväntat läge (`None` = inget läge).
    pub expected_loc: Option<Loc>,
    /// Hur faktumet når texten: `text`, `table`, `image-text`, `ocr`, `vlm`.
    pub via: String,
}

#[derive(Deserialize)]
struct RawQuestion {
    id: String,
    #[serde(default)]
    question: String,
    keywords: Vec<String>,
    expected_source: String,
    #[serde(default)]
    expected_loc: serde_json::Value,
    #[serde(default)]
    via: String,
}

/// Tolkar frågor ur JSONL-text (tomma rader hoppas över).
pub fn parse(text: &str, origin: &Path) -> Result<Vec<Question>, QuestionError> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let err = |reason: String| QuestionError::Parse {
            path: origin.to_path_buf(),
            line: n + 1,
            reason,
        };
        let raw: RawQuestion = serde_json::from_str(line).map_err(|e| err(e.to_string()))?;
        if raw.keywords.is_empty() || raw.keywords.iter().any(|k| k.trim().is_empty()) {
            return Err(err("keywords must be non-empty".to_owned()));
        }
        out.push(Question {
            id: raw.id,
            question: raw.question,
            keywords: raw.keywords,
            expected_source: raw.expected_source,
            expected_loc: Loc::from_json(&raw.expected_loc).map_err(err)?,
            via: if raw.via.is_empty() {
                "okänd".to_owned()
            } else {
                raw.via
            },
        });
    }
    Ok(out)
}

/// Läser frågefilen.
pub fn load(path: &Path) -> Result<Vec<Question>, QuestionError> {
    let text = fs::read_to_string(path).map_err(|source| QuestionError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    parse(&text, path)
}

/// En `.md` i `DST`, förberedd för sökning.
#[derive(Debug, Clone)]
pub struct MdFile {
    /// Sökväg relativt `DST` (med `/`).
    pub md: String,
    /// `source_path` ur frontmatter.
    pub source_path: Option<String>,
    /// `source_url` ur frontmatter.
    pub source_url: Option<String>,
    /// Innehållsrader efter frontmatter: (radnummer från 1, text, gällande läge).
    pub lines: Vec<(usize, String, Option<Loc>)>,
}

impl MdFile {
    /// Tolkar en `.md`.
    pub fn parse(md: &str, content: &str) -> Self {
        let (fm, body_start) = split_frontmatter(content);
        let mut file = Self {
            md: md.to_owned(),
            source_path: fm.get("source_path").cloned().flatten(),
            source_url: fm.get("source_url").cloned().flatten(),
            lines: Vec::new(),
        };
        let mut loc = None;
        for (i, line) in content.lines().enumerate().skip(body_start) {
            if let Some(l) = Loc::from_marker_line(line) {
                loc = Some(l);
                continue;
            }
            file.lines.push((i + 1, line.to_owned(), loc.clone()));
        }
        file
    }
}

/// Toppnivånycklar med strängvärde (eller `null`) ur frontmatter, och index för första
/// raden efter den. Utan frontmatter: tom tabell och 0.
pub fn split_frontmatter(content: &str) -> (BTreeMap<String, Option<String>>, usize) {
    let mut map = BTreeMap::new();
    let mut lines = content.lines().enumerate();
    if lines.next().map(|(_, l)| l) != Some("---") {
        return (map, 0);
    }
    for (i, line) in lines {
        if line == "---" {
            return (map, i + 1);
        }
        if line.starts_with(' ') {
            continue;
        }
        if let Some((k, v)) = line.split_once(": ") {
            let v = v.trim();
            let value = if v == "null" {
                None
            } else if let Some(s) = yaml_unquote(v) {
                Some(s)
            } else {
                Some(v.to_owned())
            };
            map.insert(k.to_owned(), value);
        }
    }
    (BTreeMap::new(), 0)
}

/// Avkodar en YAML-sträng med dubbla citattecken (som [`crate::writer::yaml_str`]
/// skriver den).
pub fn yaml_unquote(s: &str) -> Option<String> {
    let inner = s.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'u' => {
                let hex: String = chars.by_ref().take(4).collect();
                out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
            }
            other => out.push(other),
        }
    }
    Some(out)
}

/// Alla `.md` i `DST` (utom under `_assets/`), sorterade på sökväg.
#[derive(Debug, Clone, Default)]
pub struct MdCorpus {
    /// Filerna.
    pub files: Vec<MdFile>,
}

impl MdCorpus {
    /// Läser alla `.md` i `dst`.
    pub fn load(dst: &Path) -> Result<Self, QuestionError> {
        let io = |path: &Path| {
            let path = path.to_path_buf();
            move |source| QuestionError::Io { path, source }
        };
        let mut paths = Vec::new();
        fsio::walk(dst, &mut |p, is_dir| {
            if !is_dir && p.extension().is_some_and(|e| e == &MD_EXTENSION[1..]) {
                paths.push(p.to_path_buf());
            }
        })
        .map_err(io(dst))?;
        let mut files = Vec::new();
        for p in paths {
            let rel = p
                .strip_prefix(dst)
                .unwrap_or(&p)
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            if rel.starts_with(&format!("{ASSETS_DIR}/")) {
                continue;
            }
            let content = fs::read_to_string(&p).map_err(io(&p))?;
            files.push(MdFile::parse(&rel, &content));
        }
        files.sort_by(|a, b| a.md.cmp(&b.md));
        Ok(Self { files })
    }
}

/// En sökträff, upplöst till källa och läge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// `.md` relativt `DST`.
    pub md: String,
    /// Radnummer i `.md` (från 1).
    pub line: usize,
    /// `source_path` ur frontmatter (saknas om frontmatter saknas).
    pub source_path: Option<String>,
    /// `source_url` ur frontmatter.
    pub source_url: Option<String>,
    /// Närmaste lägesmarkör ovanför raden.
    pub loc: Option<Loc>,
}

impl Hit {
    /// Citeringen: `<source_url eller source_path> (sida N)`; utan läge bara källan.
    pub fn citation(&self) -> String {
        let src = self
            .source_url
            .as_deref()
            .or(self.source_path.as_deref())
            .unwrap_or(&self.md);
        match &self.loc {
            Some(l) => format!("{src} ({l})"),
            None => src.to_owned(),
        }
    }
}

/// Utfallet för en fråga.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Rätt källa och rätt läge (den första sådana träffen).
    Hit(Hit),
    /// Ingen rad innehåller alla sökord. `first_keyword_found` anger om det första
    /// sökordet finns någonstans (då står sökorden inte på samma rad).
    KeywordNotFound {
        /// Det första sökordet finns på någon rad.
        first_keyword_found: bool,
    },
    /// Sökorden hittades bara i andra källor.
    WrongSource(Vec<Hit>),
    /// Sökorden hittades i rätt källa men inte under förväntat läge.
    WrongLocation(Vec<Hit>),
}

impl Outcome {
    /// Sant för en träff.
    pub fn is_hit(&self) -> bool {
        matches!(self, Outcome::Hit(_))
    }

    /// Kort kategori (svenska) för rapporten.
    pub fn label(&self) -> &'static str {
        match self {
            Outcome::Hit(_) => "träff",
            Outcome::KeywordNotFound { .. } => "sökord saknas",
            Outcome::WrongSource(_) => "fel källa",
            Outcome::WrongLocation(_) => "fel läge",
        }
    }
}

/// Resultatet för en fråga.
#[derive(Debug, Clone, PartialEq)]
pub struct QuestionResult {
    /// Frågan.
    pub question: Question,
    /// Utfallet.
    pub outcome: Outcome,
}

impl QuestionResult {
    /// Orsaken till en miss i klartext (engelska, som i testernas utskrift), `None` för
    /// en träff.
    pub fn miss_reason(&self) -> Option<String> {
        let expected = self
            .question
            .expected_loc
            .as_ref()
            .map_or_else(|| "no location".to_owned(), ToString::to_string);
        let cites = |hits: &[Hit]| {
            hits.iter()
                .take(3)
                .map(|h| format!("{}:{} → {}", h.md, h.line, h.citation()))
                .collect::<Vec<_>>()
                .join("; ")
        };
        match &self.outcome {
            Outcome::Hit(_) => None,
            Outcome::KeywordNotFound {
                first_keyword_found: true,
            } => Some(format!(
                "keywords {:?} not found on one line (first keyword found)",
                self.question.keywords
            )),
            Outcome::KeywordNotFound { .. } => {
                Some(format!("keyword {:?} not found", self.question.keywords[0]))
            }
            Outcome::WrongSource(h) => Some(format!("wrong source: {}", cites(h))),
            Outcome::WrongLocation(h) => Some(format!(
                "wrong location (expected {expected}): {}",
                cites(h)
            )),
        }
    }
}

fn nfc(s: &str) -> String {
    s.nfc().collect()
}

/// Kör en fråga mot `corpus`.
pub fn resolve(corpus: &MdCorpus, q: &Question) -> QuestionResult {
    let keywords: Vec<String> = q.keywords.iter().map(|k| nfc(k).to_lowercase()).collect();
    let expected_source = nfc(&q.expected_source);
    let mut hits = Vec::new();
    let mut first_found = false;
    for file in &corpus.files {
        for (n, line, loc) in &file.lines {
            let lower = nfc(line).to_lowercase();
            if !lower.contains(&keywords[0]) {
                continue;
            }
            first_found = true;
            if keywords.iter().all(|k| lower.contains(k)) {
                hits.push(Hit {
                    md: file.md.clone(),
                    line: *n,
                    source_path: file.source_path.clone(),
                    source_url: file.source_url.clone(),
                    loc: loc.clone(),
                });
            }
        }
    }
    let right_source = |h: &Hit| h.source_path.as_deref().map(nfc) == Some(expected_source.clone());
    let outcome = if let Some(h) = hits
        .iter()
        .find(|h| right_source(h) && h.loc == q.expected_loc)
    {
        Outcome::Hit(h.clone())
    } else if hits.is_empty() {
        Outcome::KeywordNotFound {
            first_keyword_found: first_found,
        }
    } else if hits.iter().any(right_source) {
        Outcome::WrongLocation(hits.into_iter().filter(right_source).collect())
    } else {
        Outcome::WrongSource(hits)
    };
    QuestionResult {
        question: q.clone(),
        outcome,
    }
}

/// Resultatet för alla frågor.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QuestionResults {
    /// Ett resultat per fråga, i frågefilens ordning.
    pub results: Vec<QuestionResult>,
}

impl QuestionResults {
    /// (träffar, totalt) per `via`.
    pub fn per_via(&self) -> BTreeMap<String, (usize, usize)> {
        let mut m: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for r in &self.results {
            let e = m.entry(r.question.via.clone()).or_default();
            e.1 += 1;
            if r.outcome.is_hit() {
                e.0 += 1;
            }
        }
        m
    }

    /// (träffar, totalt) över alla frågor.
    pub fn totals(&self) -> (usize, usize) {
        let hits = self.results.iter().filter(|r| r.outcome.is_hit()).count();
        (hits, self.results.len())
    }

    /// Andel träffar (1,0 utan frågor).
    pub fn hit_rate(&self) -> f64 {
        let (h, t) = self.totals();
        if t == 0 { 1.0 } else { h as f64 / t as f64 }
    }

    /// Missarna.
    pub fn misses(&self) -> impl Iterator<Item = &QuestionResult> {
        self.results.iter().filter(|r| !r.outcome.is_hit())
    }
}

/// Kör alla frågor mot `dst`.
pub fn evaluate(dst: &Path, questions: &[Question]) -> Result<QuestionResults, QuestionError> {
    let corpus = MdCorpus::load(dst)?;
    Ok(evaluate_corpus(&corpus, questions))
}

/// Kör alla frågor mot en redan inläst korpus.
pub fn evaluate_corpus(corpus: &MdCorpus, questions: &[Question]) -> QuestionResults {
    QuestionResults {
        results: questions.iter().map(|q| resolve(corpus, q)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MD_PDF: &str = "---\nid: \"x\"\nsource_path: \"avtal/Avtal 2024 – leverantör.pdf\"\nsource_url: \"file://srv/p/avtal/Avtal%202024.pdf\"\nversions:\n  \"docmirror\": \"0.1.0\"\nassets: []\n---\n\n> Källa: [Avtal](<x>)\n\n<!-- docmirror:loc page=1 -->\n\nAvtalet gäller till 28 februari 2026.\n\n<!-- docmirror:loc page=3 -->\n\n| Fjällbacka | 7 990 |\n";
    const MD_XLSX: &str = "---\nsource_path: \"ekonomi/budget.xlsx\"\nsource_url: null\n---\n\n<!-- docmirror:loc sheet=\"Budget \\\"2025\\\"\" -->\n\n| Ärendo | 185000 |\n";
    const MD_DOCX: &str = "---\nsource_path: \"m/protokoll.docx\"\nsource_url: null\n---\n\nNästa möte hålls i Örnsköldsvik.\nFjällbacka nämns också här, 7 990.\n";

    fn corpus() -> MdCorpus {
        MdCorpus {
            files: vec![
                MdFile::parse("avtal/a.pdf.md", MD_PDF),
                MdFile::parse("ekonomi/budget.xlsx.md", MD_XLSX),
                MdFile::parse("m/protokoll.docx.md", MD_DOCX),
            ],
        }
    }

    fn q(keywords: &[&str], source: &str, loc: Option<Loc>) -> Question {
        Question {
            id: "q".into(),
            question: String::new(),
            keywords: keywords.iter().map(|s| (*s).to_owned()).collect(),
            expected_source: source.into(),
            expected_loc: loc,
            via: "text".into(),
        }
    }

    #[test]
    fn fr21_marker_parsing() {
        assert_eq!(
            Loc::from_marker_line("<!-- docmirror:loc page=3 -->"),
            Some(Loc::new("page", "3"))
        );
        assert_eq!(
            Loc::from_marker_line(r#"<!-- docmirror:loc sheet="Budget \"2025\"" -->"#),
            Some(Loc::new("sheet", "Budget \"2025\""))
        );
        assert_eq!(
            Loc::from_marker_line("<!-- docmirror:image-text x -->"),
            None
        );
        assert_eq!(Loc::new("page", "3").to_string(), "sida 3");
        assert_eq!(Loc::new("slide", "7").to_string(), "bild 7");
        assert_eq!(
            Loc::new("sheet", "Budget 2025").to_string(),
            "blad \"Budget 2025\""
        );
    }

    #[test]
    fn fr21_frontmatter_and_nearest_marker() {
        let f = MdFile::parse("a.md", MD_PDF);
        assert_eq!(
            f.source_path.as_deref(),
            Some("avtal/Avtal 2024 – leverantör.pdf")
        );
        assert_eq!(
            f.source_url.as_deref(),
            Some("file://srv/p/avtal/Avtal%202024.pdf")
        );
        let line = |needle: &str| f.lines.iter().find(|(_, l, _)| l.contains(needle)).unwrap();
        // Källraden står före första markören: inget läge.
        assert_eq!(line("Källa").2, None);
        assert_eq!(line("28 februari").2, Some(Loc::new("page", "1")));
        assert_eq!(line("Fjällbacka").2, Some(Loc::new("page", "3")));
        // Frontmatter söks inte.
        assert!(!f.lines.iter().any(|(_, l, _)| l.contains("source_path")));
        assert_eq!(yaml_unquote(r#""a\"b\\cå""#).as_deref(), Some("a\"b\\cå"));
    }

    #[test]
    fn fr21_hit_is_case_insensitive_and_cites_source() {
        let c = corpus();
        let r = resolve(
            &c,
            &q(
                &["28 FEBRUARI 2026"],
                "avtal/Avtal 2024 – leverantör.pdf",
                Some(Loc::new("page", "1")),
            ),
        );
        let Outcome::Hit(h) = &r.outcome else {
            panic!("{r:?}")
        };
        assert_eq!(h.citation(), "file://srv/p/avtal/Avtal%202024.pdf (sida 1)");
        assert!(r.miss_reason().is_none());
        // Utan source_url citeras source_path; bladnamn med citattecken.
        let r = resolve(
            &c,
            &q(
                &["ärendo", "185000"],
                "ekonomi/budget.xlsx",
                Some(Loc::new("sheet", "Budget \"2025\"")),
            ),
        );
        let Outcome::Hit(h) = &r.outcome else {
            panic!("{r:?}")
        };
        assert_eq!(
            h.citation(),
            "ekonomi/budget.xlsx (blad \"Budget \"2025\"\")"
        );
    }

    #[test]
    fn fr21_expected_source_is_compared_in_nfc() {
        let c = corpus();
        let nfd: String = "avtal/Avtal 2024 – leverantör.pdf".nfd().collect();
        let r = resolve(&c, &q(&["28 februari"], &nfd, Some(Loc::new("page", "1"))));
        assert!(r.outcome.is_hit(), "{r:?}");
    }

    #[test]
    fn fr21_wrong_location() {
        let c = corpus();
        let r = resolve(
            &c,
            &q(
                &["Fjällbacka", "7 990"],
                "avtal/Avtal 2024 – leverantör.pdf",
                Some(Loc::new("page", "2")),
            ),
        );
        let Outcome::WrongLocation(h) = &r.outcome else {
            panic!("{r:?}")
        };
        // Bara träffarna i rätt källa listas.
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].loc, Some(Loc::new("page", "3")));
        assert!(r.miss_reason().unwrap().contains("wrong location"));
    }

    #[test]
    fn fr21_wrong_source() {
        let c = corpus();
        let r = resolve(&c, &q(&["Örnsköldsvik"], "annat/dokument.docx", None));
        let Outcome::WrongSource(h) = &r.outcome else {
            panic!("{r:?}")
        };
        assert_eq!(h[0].source_path.as_deref(), Some("m/protokoll.docx"));
        assert_eq!(h[0].citation(), "m/protokoll.docx");
        assert!(r.miss_reason().unwrap().contains("wrong source"));
    }

    #[test]
    fn fr21_keyword_not_found_and_not_on_one_line() {
        let c = corpus();
        let r = resolve(&c, &q(&["Blåbärssoppa"], "x", None));
        assert_eq!(
            r.outcome,
            Outcome::KeywordNotFound {
                first_keyword_found: false
            }
        );
        assert!(r.miss_reason().unwrap().contains("not found"));
        let r = resolve(&c, &q(&["Örnsköldsvik", "7 990"], "m/protokoll.docx", None));
        assert_eq!(
            r.outcome,
            Outcome::KeywordNotFound {
                first_keyword_found: true
            }
        );
    }

    #[test]
    fn fr21_totals_per_via() {
        let c = corpus();
        let mut qs = vec![
            q(&["Örnsköldsvik"], "m/protokoll.docx", None),
            q(&["saknas"], "m/protokoll.docx", None),
        ];
        qs[1].via = "ocr".into();
        let r = evaluate_corpus(&c, &qs);
        assert_eq!(r.totals(), (1, 2));
        assert_eq!(r.per_via()["text"], (1, 1));
        assert_eq!(r.per_via()["ocr"], (0, 1));
        assert!((r.hit_rate() - 0.5).abs() < 1e-9);
        assert_eq!(r.misses().count(), 1);
    }

    #[test]
    fn fr21_parse_questions_file_format() {
        let text = r#"{"id": "q04", "question": "?", "keywords": ["Fjällbacka", "7 990"], "expected_source": "avtal/a.pdf", "expected_loc": {"page": 3}, "via": "table"}

{"id": "q16", "keywords": ["Ärendo"], "expected_source": "e/b.xlsx", "expected_loc": {"sheet": "Budget 2025"}, "via": "table"}
{"id": "q18", "keywords": ["Åke"], "expected_source": "w/o.html", "expected_loc": null, "via": "text"}"#;
        let qs = parse(text, Path::new("q.jsonl")).unwrap();
        assert_eq!(qs.len(), 3);
        assert_eq!(qs[0].expected_loc, Some(Loc::new("page", "3")));
        assert_eq!(qs[1].expected_loc, Some(Loc::new("sheet", "Budget 2025")));
        assert_eq!(qs[2].expected_loc, None);
        let bad = r#"{"id": "x", "keywords": [], "expected_source": "a"}"#;
        assert!(matches!(
            parse(bad, Path::new("q.jsonl")),
            Err(QuestionError::Parse { line: 1, .. })
        ));
    }

    #[test]
    fn fr21_corpus_questions_file_parses() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/questions.jsonl");
        let qs = load(&path).unwrap();
        assert_eq!(qs.len(), 25);
        assert!(qs.iter().any(|q| q.via == "image-text"));
    }
}
