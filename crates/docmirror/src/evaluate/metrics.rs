//! Mätvärden ur ett befintligt `DST` (index, `.md` och SVG-filer) för rapporten:
//! statusfördelning, SVG-statistik per bildklass, återanvändning, hur mycket av Doclings
//! bildtext som blir `<text>` i SVG:n, samt fakta om tabeller, lägesmarkörer och svenska
//! tecken per dokument.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::Event;

use super::questions::split_frontmatter;
use crate::index::{
    AssetKind, AssetMode, AssetRecord, AssetStatus, DocRecord, DocStatus, Id, Index,
};

/// Statusens namn som i index och frontmatter.
pub fn status_name(s: DocStatus) -> &'static str {
    match s {
        DocStatus::Ok => "ok",
        DocStatus::Partial => "partial",
        DocStatus::Unsupported => "unsupported",
        DocStatus::Failed => "failed",
    }
}

/// Bildklassens namn som i indexet.
pub fn kind_name(k: AssetKind) -> &'static str {
    match k {
        AssetKind::Diagram => "diagram",
        AssetKind::Photo => "photo",
        AssetKind::Unknown => "unknown",
    }
}

/// Normaliserade ord: gemener, delat på allt som inte är bokstav eller siffra, ord med
/// minst två tecken (enstaka tecken är oftast OCR-brus eller tabellstreck).
pub fn words(text: &str) -> BTreeSet<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 2)
        .map(str::to_owned)
        .collect()
}

/// Text i en SVG: innehållet i `<text>`-element (inklusive `<tspan>`/`<textPath>` inuti),
/// med teckenreferenser och fördefinierade entiteter upplösta. Varje `<text>` blir en
/// rad. Returnerar (antal `<text>`-element, texten) eller ett fel om XML:en inte går att
/// läsa.
pub fn svg_text(svg: &str) -> Result<(usize, String), String> {
    let mut reader = Reader::from_str(svg);
    let mut depth_in_text = 0usize;
    let mut count = 0usize;
    let mut out = String::new();
    loop {
        let event = reader.read_event().map_err(|e| e.to_string())?;
        match event {
            Event::Start(ref e) => {
                let local = e.local_name();
                let name: &str = local.as_ref();
                if depth_in_text > 0 {
                    depth_in_text += 1;
                } else if name == "text" {
                    count += 1;
                    depth_in_text = 1;
                }
            }
            Event::Empty(ref e) => {
                let local = e.local_name();
                if depth_in_text == 0 && AsRef::<str>::as_ref(&local) == "text" {
                    count += 1;
                }
            }
            Event::End(_) if depth_in_text > 0 => {
                depth_in_text -= 1;
                if depth_in_text == 0 {
                    out.push('\n');
                } else {
                    // Avgränsa tspan-delar så att ord inte klistras ihop.
                    out.push(' ');
                }
            }
            Event::Text(t) if depth_in_text > 0 => out.push_str(AsRef::<str>::as_ref(&t)),
            Event::CData(t) if depth_in_text > 0 => {
                out.push_str(&t.into_inner());
            }
            Event::GeneralRef(r) if depth_in_text > 0 => {
                if r.is_char_ref() {
                    if let Ok(Some(c)) = r.resolve_char_ref() {
                        out.push(c);
                    }
                } else {
                    out.push_str(match AsRef::<str>::as_ref(&r) {
                        "lt" => "<",
                        "gt" => ">",
                        "amp" => "&",
                        "apos" => "'",
                        "quot" => "\"",
                        _ => "",
                    });
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok((count, out))
}

/// Hur mycket av bildtexten som finns som `<text>` i SVG:n.
#[derive(Debug, Clone, PartialEq)]
pub struct TextOverlap {
    /// Unika ord i Doclings bildtext.
    pub image_words: usize,
    /// Av dem: ord som också finns i SVG:ns `<text>`.
    pub found: usize,
    /// Antal `<text>`-element i SVG:n.
    pub svg_text_elements: usize,
}

impl TextOverlap {
    /// Andel (`None` om bildtexten saknar ord).
    pub fn ratio(&self) -> Option<f64> {
        (self.image_words > 0).then(|| self.found as f64 / self.image_words as f64)
    }
}

/// Jämför bildtext med SVG-text (unika normaliserade ord, se [`words`]).
pub fn text_overlap(image_text: &str, svg: &str) -> Result<TextOverlap, String> {
    let (n, text) = svg_text(svg)?;
    let img = words(image_text);
    let svg_words = words(&text);
    Ok(TextOverlap {
        image_words: img.len(),
        found: img.intersection(&svg_words).count(),
        svg_text_elements: n,
    })
}

/// Fakta om en `.md`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MdFacts {
    /// Markdown-tabeller (avgränsningsrader `| --- |`).
    pub tables: usize,
    /// Lägesmarkörer.
    pub loc_markers: usize,
    /// Bildtextblock.
    pub image_text_blocks: usize,
    /// Tecknen å, ä, ö, Å, Ä, Ö i innehållet (efter frontmatter och källrad).
    pub swedish_chars: usize,
    /// Tecken som tyder på trasig kodning: `Ã` följt av ett annat tecken (UTF-8 läst
    /// som Latin-1), U+FFFD, och kombinerande ring/trema (NFD i stället för NFC).
    pub suspicious_chars: usize,
    /// Bildtext per asset-id (första blocket för id:t).
    pub image_texts: BTreeMap<Id, String>,
}

/// Läser fakta ur en `.md`.
pub fn md_facts(content: &str) -> MdFacts {
    let (_, body_start) = split_frontmatter(content);
    let mut f = MdFacts::default();
    let mut block: Option<(Option<Id>, Vec<&str>)> = None;
    let mut seen_source_line = false;
    for line in content.lines().skip(body_start) {
        if let Some((id, lines)) = block.as_mut() {
            if line.trim() == "<!-- /docmirror:image-text -->" {
                if let Some(id) = id.take() {
                    f.image_texts.entry(id).or_insert_with(|| lines.join("\n"));
                }
                block = None;
            } else {
                lines.push(line);
            }
        } else if let Some(rest) = line.trim().strip_prefix("<!-- docmirror:image-text ") {
            f.image_text_blocks += 1;
            let id = rest
                .strip_suffix("-->")
                .and_then(|s| Id::parse(s.trim()).ok());
            block = Some((id, Vec::new()));
            continue;
        }
        if !seen_source_line && line.starts_with("> Källa:") {
            seen_source_line = true;
            continue;
        }
        let t = line.trim_start();
        if t.starts_with("<!-- docmirror:loc ") {
            f.loc_markers += 1;
        }
        if t.starts_with("| ---") || t.starts_with("|---") {
            f.tables += 1;
        }
        f.swedish_chars += line.chars().filter(|c| "åäöÅÄÖ".contains(*c)).count();
        let mut prev = ' ';
        for c in line.chars() {
            if (prev == 'Ã' && matches!(c, '¥' | '¤' | '¶' | '…' | '„' | '–'))
                || c == '\u{FFFD}'
                || matches!(c, '\u{030A}' | '\u{0308}')
            {
                f.suspicious_chars += 1;
            }
            prev = c;
        }
    }
    f
}

/// Ett dokument i `DST` med fakta ur dess `.md`.
#[derive(Debug, Clone)]
pub struct DocAnalysis {
    /// Posten i indexet.
    pub record: DocRecord,
    /// Fakta ur `.md` (`None` om filen inte gick att läsa).
    pub facts: Option<MdFacts>,
}

/// Ett vektorasset med textjämförelse.
#[derive(Debug, Clone)]
pub struct VectorAnalysis {
    /// Assetet.
    pub asset: AssetRecord,
    /// Dokument (källsökvägar) som refererar till det.
    pub sources: Vec<String>,
    /// Doclings bildtext ur `.md` (om någon).
    pub image_text: Option<String>,
    /// Jämförelsen, eller felet om SVG:n inte gick att läsa.
    pub overlap: Result<TextOverlap, String>,
}

/// SVG-statistik för en bildklass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClassStats {
    /// Assets i klassen.
    pub total: usize,
    /// Vektoriserade (`mode = vector`, `status = ok`).
    pub vector_ok: usize,
    /// Försök som misslyckades (`vector_failed`, originalrastret används).
    pub vector_failed: usize,
    /// Raster utan försök (foton, `--no-svg`).
    pub raster: usize,
    /// Misslyckade assets (`status = failed`).
    pub failed: usize,
}

impl ClassStats {
    /// Andel lyckade av försöken (`None` utan försök).
    pub fn success_ratio(&self) -> Option<f64> {
        let tried = self.vector_ok + self.vector_failed;
        (tried > 0).then(|| self.vector_ok as f64 / tried as f64)
    }
}

/// Analysen av ett `DST`.
#[derive(Debug, Clone, Default)]
pub struct DstAnalysis {
    /// Dokumenten, sorterade på källsökväg.
    pub docs: Vec<DocAnalysis>,
    /// Alla assets i indexet.
    pub assets: Vec<AssetRecord>,
    /// Vektorassets med textjämförelse.
    pub vectors: Vec<VectorAnalysis>,
}

impl DstAnalysis {
    /// Läser indexet och `.md`-filerna i `dst`.
    pub fn load(dst: &Path) -> Result<Self, crate::index::IndexError> {
        let index = Index::load(dst)?;
        Ok(Self::from_index(dst, &index))
    }

    /// Analys utifrån ett redan inläst index.
    pub fn from_index(dst: &Path, index: &Index) -> Self {
        let mut docs: Vec<DocAnalysis> = index
            .docs()
            .map(|d| DocAnalysis {
                record: d.clone(),
                facts: fs::read_to_string(dst.join(&d.md))
                    .ok()
                    .map(|c| md_facts(&c)),
            })
            .collect();
        docs.sort_by(|a, b| a.record.source_path.cmp(&b.record.source_path));
        let assets: Vec<AssetRecord> = index.assets().cloned().collect();

        let mut sources: HashMap<Id, Vec<String>> = HashMap::new();
        let mut texts: HashMap<Id, String> = HashMap::new();
        for d in &docs {
            for id in &d.record.assets {
                let s = sources.entry(*id).or_default();
                if !s.contains(&d.record.source_path) {
                    s.push(d.record.source_path.clone());
                }
            }
            if let Some(f) = &d.facts {
                for (id, t) in &f.image_texts {
                    texts.entry(*id).or_insert_with(|| t.clone());
                }
            }
        }
        let vectors = assets
            .iter()
            .filter(|a| a.mode == AssetMode::Vector)
            .map(|a| {
                let image_text = texts.get(&a.key).cloned();
                let overlap = fs::read_to_string(dst.join(&a.path))
                    .map_err(|e| e.to_string())
                    .and_then(|svg| text_overlap(image_text.as_deref().unwrap_or(""), &svg));
                VectorAnalysis {
                    asset: a.clone(),
                    sources: sources.get(&a.key).cloned().unwrap_or_default(),
                    image_text,
                    overlap,
                }
            })
            .collect();
        Self {
            docs,
            assets,
            vectors,
        }
    }

    /// Antal dokument per status (alla fyra statusar, även 0).
    pub fn status_counts(&self) -> BTreeMap<&'static str, usize> {
        let mut m: BTreeMap<&'static str, usize> = ["ok", "partial", "unsupported", "failed"]
            .into_iter()
            .map(|s| (s, 0))
            .collect();
        for d in &self.docs {
            *m.entry(status_name(d.record.status)).or_default() += 1;
        }
        m
    }

    /// SVG-statistik per bildklass.
    pub fn class_stats(&self) -> BTreeMap<&'static str, ClassStats> {
        let mut m: BTreeMap<&'static str, ClassStats> = BTreeMap::new();
        for a in &self.assets {
            let s = m.entry(kind_name(a.kind)).or_default();
            s.total += 1;
            match (a.mode, a.status) {
                (_, AssetStatus::Failed) => s.failed += 1,
                (AssetMode::Vector, _) => s.vector_ok += 1,
                (AssetMode::Raster, AssetStatus::VectorFailed) => s.vector_failed += 1,
                (AssetMode::Raster, AssetStatus::Ok) => s.raster += 1,
            }
        }
        m
    }

    /// Median och max av SVG-storleken i byte (`None` utan SVG).
    pub fn svg_sizes(&self) -> Option<(u64, u64)> {
        let mut sizes: Vec<u64> = self
            .assets
            .iter()
            .filter(|a| a.mode == AssetMode::Vector)
            .map(|a| a.bytes)
            .collect();
        median_max(&mut sizes)
    }

    /// (bildreferenser i dokumenten, unika assets bland dem): återanvändningsandelen är
    /// `1 − unika/referenser`.
    pub fn asset_references(&self) -> (usize, usize) {
        let refs: Vec<Id> = self
            .docs
            .iter()
            .flat_map(|d| d.record.assets.iter().copied())
            .collect();
        let unique: BTreeSet<Id> = refs.iter().copied().collect();
        (refs.len(), unique.len())
    }

    /// Total textjämförelse över alla vektorassets med bildtext: (ord i bildtexten,
    /// av dem i SVG:n).
    pub fn overlap_totals(&self) -> (usize, usize) {
        self.vectors
            .iter()
            .filter_map(|v| v.overlap.as_ref().ok())
            .fold((0, 0), |(w, f), o| (w + o.image_words, f + o.found))
    }
}

/// Median (vid jämnt antal medelvärdet av de två mittersta, avrundat nedåt) och max.
pub fn median_max(values: &mut [u64]) -> Option<(u64, u64)> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    let n = values.len();
    let median = if n % 2 == 1 {
        values[n / 2]
    } else {
        (values[n / 2 - 1] + values[n / 2]) / 2
    };
    Some((median, values[n - 1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr21_svg_text_collects_text_and_tspans() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><g><text x="1">Styrgrupp <tspan>Åsa</tspan><tspan>Lindqvist</tspan></text><path d="M0 0"/><text/><text>A &amp; B &#229;r</text></g><title>ignoreras</title></svg>"#;
        let (n, text) = svg_text(svg).unwrap();
        assert_eq!(n, 3);
        assert!(text.contains("Styrgrupp"));
        assert!(text.contains("Åsa Lindqvist"), "{text:?}");
        assert!(text.contains("A & B år"));
        assert!(!text.contains("ignoreras"));
        assert!(svg_text("<svg><text>trasig</svg>").is_err());
    }

    #[test]
    fn fr21_text_overlap_counts_unique_normalised_words() {
        let svg = r#"<svg><text>KERSTIN ålund</text><text>Juridik,</text></svg>"#;
        let o = text_overlap("Kerstin Ålund\n| Juridik |\nLennart Hägg\nx", svg).unwrap();
        // Ord: kerstin, ålund, juridik, lennart, hägg ("x" är för kort).
        assert_eq!(o.image_words, 5);
        assert_eq!(o.found, 3);
        assert_eq!(o.svg_text_elements, 2);
        assert!((o.ratio().unwrap() - 0.6).abs() < 1e-9);
        // Bara banor: ingen text alls.
        let o = text_overlap("Kerstin", r#"<svg><path d="M0 0"/></svg>"#).unwrap();
        assert_eq!((o.found, o.svg_text_elements), (0, 0));
        assert_eq!(text_overlap("", "<svg/>").unwrap().ratio(), None);
    }

    #[test]
    fn fr21_md_facts() {
        let id = "3fq7aaaaaaaaaaaaaaaaaaaaaa";
        let md = format!(
            "---\nsource_path: \"å.pdf\"\n---\n\n> Källa: [Åäö.pdf](<x>)\n\n<!-- docmirror:loc page=1 -->\n\n| a | b |\n| --- | --- |\n| ö | x |\n\n![Bild 1](../_assets/3f/{id}.svg)\n<!-- docmirror:image-text {id} -->\nKerstin Ålund\nJuridik\n<!-- /docmirror:image-text -->\n\n<!-- docmirror:loc page=2 -->\nTrasig kodning: GÃ¶teborg\n"
        );
        let f = md_facts(&md);
        assert_eq!(f.tables, 1);
        assert_eq!(f.loc_markers, 2);
        assert_eq!(f.image_text_blocks, 1);
        // ö (tabell) + Å (bildtext); källraden och frontmatter räknas inte.
        assert_eq!(f.swedish_chars, 2);
        assert_eq!(f.suspicious_chars, 1);
        let id = Id::parse(id).unwrap();
        assert_eq!(f.image_texts[&id], "Kerstin Ålund\nJuridik");
    }

    #[test]
    fn median_and_max() {
        assert_eq!(median_max(&mut []), None);
        assert_eq!(median_max(&mut [5, 1, 3]), Some((3, 5)));
        assert_eq!(median_max(&mut [4, 1, 3, 10]), Some((3, 10)));
    }
}
