//! Rendering av utvärderingsrapporten till Markdown (svenska).
//!
//! Avsnitt per kombination: tid och genomströmning (totalt och per filtyp), status,
//! SVG (per bildklass, storlek, återanvändning, bildtext som `<text>`), bilder sida vid
//! sida, sök- och spårbarhetstest, invarianter och iakttagelser (automatiska fakta och
//! rubriker för manuella anteckningar).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::metrics::{kind_name, status_name};
use super::questions::{Outcome, QuestionResults};
use super::{CombinationResult, Report};
use crate::index::AssetMode;
use crate::pipeline::Summary;

/// Tal med decimalkomma.
fn num(x: f64, decimals: usize) -> String {
    format!("{x:.decimals$}").replace('.', ",")
}

/// Andel i procent, t.ex. `82 %`; `–` när nämnaren är 0.
fn pct(part: usize, whole: usize) -> String {
    if whole == 0 {
        "–".to_owned()
    } else {
        format!("{} %", num(100.0 * part as f64 / whole as f64, 0))
    }
}

fn ratio_pct(r: Option<f64>) -> String {
    r.map_or_else(|| "–".to_owned(), |r| format!("{} %", num(100.0 * r, 0)))
}

fn per_sec(n: f64, secs: f64) -> String {
    if secs > 0.0 {
        num(n / secs, 2)
    } else {
        "–".to_owned()
    }
}

/// Cellinnehåll i en Markdown-tabell (`|` och radbrytningar escapas).
fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace(['\n', '\r'], " ")
}

fn bytes(n: u64) -> String {
    if n >= 1024 * 1024 {
        format!("{} MiB", num(n as f64 / (1024.0 * 1024.0), 1))
    } else if n >= 1024 {
        format!("{} KiB", num(n as f64 / 1024.0, 1))
    } else {
        format!("{n} B")
    }
}

/// Renderar hela rapporten.
pub fn render(r: &Report) -> String {
    let mut s = String::new();
    let date = r.generated_at.get(..10).unwrap_or(&r.generated_at);
    let _ = writeln!(s, "# Utvärdering av docmirror {date}\n");
    for n in &r.notes {
        let _ = writeln!(s, "> **Obs:** {n}\n");
    }
    let _ = writeln!(s, "- Genererad: {}", r.generated_at);
    let _ = writeln!(s, "- docmirror: {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(s, "- `SRC`: `{}`", r.src);
    let _ = writeln!(s, "- `DST`: `{}`", r.dst.display());
    let mode = if r.no_convert {
        "bara analys av befintligt `DST` (`--no-convert`)".to_owned()
    } else if r.convert_flags.is_empty() {
        "`convert` i processen".to_owned()
    } else {
        format!("`convert {}` i processen", r.convert_flags.join(" "))
    };
    let _ = writeln!(s, "- Körning: {mode}");
    let _ = writeln!(
        s,
        "- Frågor: {}",
        r.questions_file.as_ref().map_or_else(
            || "inga (sök- och spårbarhetstestet hoppas över)".to_owned(),
            |p| format!("`{}`", p.display())
        )
    );
    let labels: Vec<String> = r
        .combos
        .iter()
        .map(|c| format!("`{}`", c.combo.label))
        .collect();
    let _ = writeln!(s, "- Kombinationer (backend-modell): {}", labels.join(", "));
    s.push('\n');

    overview(&mut s, r);
    for c in &r.combos {
        combination(&mut s, r, c);
    }
    manual_notes(&mut s);
    s
}

/// Sammanställning över kombinationerna.
fn overview(s: &mut String, r: &Report) {
    s.push_str("## Sammanfattning\n\n");
    s.push_str("| Kombination | VLM | SVG | Dokument | ok | partial | unsupported | failed | Frågor (rätt källa och läge) | Invarianter |\n");
    s.push_str("|---|---|---|---|---|---|---|---|---|---|\n");
    for c in &r.combos {
        let st = c.analysis.status_counts();
        let q = c.questions.as_ref().map_or_else(
            || "–".to_owned(),
            |q| {
                let (h, t) = q.totals();
                format!("{h}/{t} ({})", pct(h, t))
            },
        );
        let inv = match &c.invariants {
            Ok(()) => "håller".to_owned(),
            Err(e) => format!("{} brott", e.len()),
        };
        let _ = writeln!(
            s,
            "| `{}` | {} | {} | {} | {} | {} | {} | {} | {q} | {inv} |",
            c.combo.label,
            on_off(c.vlm_enabled),
            on_off(c.svg_enabled),
            c.analysis.docs.len(),
            st["ok"],
            st["partial"],
            st["unsupported"],
            st["failed"],
        );
    }
    s.push('\n');
}

fn on_off(b: bool) -> &'static str {
    if b { "på" } else { "av" }
}

fn combination(s: &mut String, r: &Report, c: &CombinationResult) {
    let _ = writeln!(s, "## Kombination `{}`\n", c.combo.label);
    let _ = writeln!(
        s,
        "Docling-backend `{}`, VLM-modell `{}` (VLM {}), SVG {}, `DST` `{}`.\n",
        super::backend_name(c.combo.backend),
        c.combo.model.as_str(),
        on_off(c.vlm_enabled),
        on_off(c.svg_enabled),
        c.combo.dst.display()
    );
    if let Some(e) = &c.error {
        let _ = writeln!(s, "> **Fel:** konverteringen avbröts: {}\n", cell(e));
    }
    throughput(s, c);
    status(s, c);
    svg(s, c);
    images(s, r, c);
    questions(s, c);
    invariants(s, c);
    observations(s, c);
}

fn throughput(s: &mut String, c: &CombinationResult) {
    s.push_str("### Tid och genomströmning\n\n");
    let Some(sum) = &c.summary else {
        s.push_str(
            "Ingen konvertering i den här körningen (`--no-convert` eller fel); tider saknas.\n\n",
        );
        return;
    };
    let _ = writeln!(
        s,
        "Konverterade {} av {} filer ({} oförändrade) på {} s väggtid: {} filer/s, {} sidor/s, {} bilder/s. Nya assets {}, återanvända {}, överhoppade bilder {}, misslyckade {}, ej vektoriserade {}.\n",
        sum.converted,
        sum.files,
        sum.unchanged,
        num(sum.elapsed_secs, 2),
        per_sec(sum.converted as f64, sum.elapsed_secs),
        num(sum.pages_per_sec, 2),
        num(sum.images_per_sec, 2),
        sum.new_assets,
        sum.reused_assets,
        sum.images_skipped,
        sum.images_failed,
        sum.images_vector_failed,
    );
    if sum.unchanged > 0 && sum.converted < sum.files {
        s.push_str("Oförändrade filer konverterades inte och ingår inte i tiderna; kör mot ett tomt `DST` eller med `--force` för fullständiga tider.\n\n");
    }
    if sum.documents.is_empty() {
        return;
    }
    s.push_str("Per filtyp (tid per dokument mätt i uppgiften, från konvertering till skriven `.md`; samtidiga dokument räknas var för sig, så per-filtypsvärdena är genomströmning per arbetare):\n\n");
    s.push_str("| Filtyp | Filer | Sidor | Bilder | Summa tid (s) | Medel per fil (s) | Filer/s | Sidor/s | Bilder/s |\n");
    s.push_str("|---|---|---|---|---|---|---|---|---|\n");
    for (ft, row) in per_filetype(sum) {
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            cell(&ft),
            row.files,
            row.pages,
            row.images,
            num(row.secs, 2),
            num(row.secs / row.files.max(1) as f64, 2),
            per_sec(row.files as f64, row.secs),
            per_sec(row.pages as f64, row.secs),
            per_sec(row.images as f64, row.secs),
        );
    }
    s.push('\n');
    s.push_str("<details><summary>Per dokument</summary>\n\n");
    s.push_str("| Källa | Filtyp | Väg | Status | Sidor | Bilder | Tid (s) |\n|---|---|---|---|---|---|---|\n");
    let mut docs = sum.documents.clone();
    docs.sort_by(|a, b| a.source_path.cmp(&b.source_path));
    for d in &docs {
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {} | {} | {} |",
            cell(&d.source_path),
            cell(&d.filetype),
            d.route.as_deref().unwrap_or("–"),
            status_name(d.status),
            d.pages,
            d.images,
            num(d.elapsed_secs, 2)
        );
    }
    s.push_str("\n</details>\n\n");
}

#[derive(Default)]
struct TypeRow {
    files: usize,
    pages: u64,
    images: u64,
    secs: f64,
}

fn per_filetype(sum: &Summary) -> BTreeMap<String, TypeRow> {
    let mut m: BTreeMap<String, TypeRow> = BTreeMap::new();
    for d in &sum.documents {
        let r = m.entry(d.filetype.clone()).or_default();
        r.files += 1;
        r.pages += d.pages;
        r.images += d.images;
        r.secs += d.elapsed_secs;
    }
    m
}

fn status(s: &mut String, c: &CombinationResult) {
    s.push_str("### Status\n\n");
    let st = c.analysis.status_counts();
    let total = c.analysis.docs.len();
    s.push_str("| Status | Filer | Andel |\n|---|---|---|\n");
    for k in ["ok", "partial", "unsupported", "failed"] {
        let v = st[k];
        let _ = writeln!(s, "| {k} | {v} | {} |", pct(v, total));
    }
    let _ = writeln!(s, "| **totalt** | {total} | |\n");
    let not_ok: Vec<_> = c
        .analysis
        .docs
        .iter()
        .filter(|d| d.record.status_reason.is_some())
        .collect();
    if !not_ok.is_empty() {
        s.push_str("| Källa | Status | Orsak |\n|---|---|---|\n");
        for d in not_ok {
            let _ = writeln!(
                s,
                "| {} | {} | {} |",
                cell(&d.record.source_path),
                status_name(d.record.status),
                cell(d.record.status_reason.as_deref().unwrap_or(""))
            );
        }
        s.push('\n');
    }
}

fn svg(s: &mut String, c: &CombinationResult) {
    let a = &c.analysis;
    s.push_str("### SVG\n\n");
    if a.assets.is_empty() {
        s.push_str("Inga assets i `DST`.\n\n");
        return;
    }
    if !c.svg_enabled {
        s.push_str(
            "Vektorisering var avstängd (`--no-svg`) i den här kombinationen; inga SVG-försök.\n\n",
        );
    }
    s.push_str("| Bildklass | Assets | SVG (ok) | Misslyckad SVG (`vector_failed`) | Raster utan försök | Misslyckade | Andel lyckade SVG |\n");
    s.push_str("|---|---|---|---|---|---|---|\n");
    for (k, cs) in a.class_stats() {
        let _ = writeln!(
            s,
            "| {k} | {} | {} | {} | {} | {} | {} |",
            cs.total,
            cs.vector_ok,
            cs.vector_failed,
            cs.raster,
            cs.failed,
            ratio_pct(cs.success_ratio())
        );
    }
    s.push('\n');
    match a.svg_sizes() {
        Some((median, max)) => {
            let _ = writeln!(
                s,
                "SVG-storlek: median {}, max {}.\n",
                bytes(median),
                bytes(max)
            );
        }
        None => s.push_str("SVG-storlek: inga SVG:er.\n\n"),
    }
    let (refs, unique) = a.asset_references();
    let _ = write!(
        s,
        "Återanvändning i `DST`: {refs} bildreferenser i dokumenten till {unique} unika assets, andel återanvända referenser {}.",
        pct(refs - unique, refs)
    );
    if let Some(sum) = &c.summary {
        let _ = writeln!(
            s,
            " I den här körningen: {} nya och {} återanvända assets ({}).",
            sum.new_assets,
            sum.reused_assets,
            pct(
                sum.reused_assets as usize,
                (sum.new_assets + sum.reused_assets) as usize
            )
        );
    }
    if !s.ends_with('\n') {
        s.push('\n');
    }
    s.push('\n');

    s.push_str("#### Bildtext som `<text>` i SVG:n\n\n");
    if a.vectors.is_empty() {
        s.push_str("Inga vektorassets att jämföra.\n\n");
        return;
    }
    let (words, found) = a.overlap_totals();
    let _ = writeln!(
        s,
        "Andel av Doclings bildtext (unika normaliserade ord, minst två tecken, gemener) som återfinns i SVG:ns `<text>`/`<tspan>`: **{found} av {words} ord ({})**. Låg andel betyder att texten ritas som banor eller utelämnas; då är bildtextblocket i `.md` den enda sökbara texten.\n",
        pct(found, words)
    );
    s.push_str("| Asset | Klass | Källa | Storlek | `<text>`-element | Ord i bildtext | Varav i SVG | Andel |\n");
    s.push_str("|---|---|---|---|---|---|---|---|\n");
    for v in &a.vectors {
        let src = cell(&v.sources.join(", "));
        match &v.overlap {
            Ok(o) => {
                let _ = writeln!(
                    s,
                    "| `{}` | {} | {src} | {} | {} | {} | {} | {} |",
                    v.asset.key,
                    kind_name(v.asset.kind),
                    bytes(v.asset.bytes),
                    o.svg_text_elements,
                    o.image_words,
                    o.found,
                    ratio_pct(o.ratio())
                );
            }
            Err(e) => {
                let _ = writeln!(
                    s,
                    "| `{}` | {} | {src} | {} | – | – | – | SVG kunde inte läsas: {} |",
                    v.asset.key,
                    kind_name(v.asset.kind),
                    bytes(v.asset.bytes),
                    cell(e)
                );
            }
        }
    }
    s.push('\n');
}

fn images(s: &mut String, r: &Report, c: &CombinationResult) {
    s.push_str("### Bilder sida vid sida\n\n");
    if c.images.is_empty() {
        s.push_str("Inga vektorassets; inget att jämföra.\n\n");
        return;
    }
    let _ = write!(
        s,
        "Original till vänster, SVG renderad till PNG med `resvg` i originalets storlek till höger. Bilderna ligger i `{}/`.",
        r.image_dir
    );
    if r.fonts == 0 {
        s.push_str(" **Inga typsnitt fanns** där rapporten genererades (`FROM scratch`), så `<text>`-element syns inte i de renderade PNG:erna; banor och ytor syns.");
    }
    s.push_str("\n\n| Asset | Källa | Original | SVG (resvg) |\n|---|---|---|---|\n");
    for img in &c.images {
        let sources = c
            .analysis
            .vectors
            .iter()
            .find(|v| v.asset.key == img.asset)
            .map(|v| v.sources.join(", "))
            .unwrap_or_default();
        let link = |p: &Option<String>, alt: &str| {
            p.as_ref()
                .map_or_else(|| "–".to_owned(), |p| format!("![{alt}]({p})"))
        };
        let mut notes = String::new();
        for n in &img.notes {
            let _ = write!(notes, "<br>{}", cell(n));
        }
        let _ = writeln!(
            s,
            "| `{}` | {} | {} | {}{notes} |",
            img.asset,
            cell(&sources),
            link(&img.original, "original"),
            link(&img.rendered, "SVG"),
        );
    }
    s.push('\n');
}

fn questions(s: &mut String, c: &CombinationResult) {
    s.push_str("### Sök- och spårbarhetstest\n\n");
    let Some(q) = &c.questions else {
        s.push_str("Ingen frågefil; testet kördes inte.\n\n");
        return;
    };
    let (h, t) = q.totals();
    let _ = writeln!(
        s,
        "Sökorden söks bokstavligt och skiftlägesokänsligt i alla `.md` i `DST` (alla sökord på samma rad). Träffen löses upp till källa via frontmatter (`source_path`) och till läge via närmaste `docmirror:loc`-markör ovanför raden. **Rätt källa och rätt läge: {h} av {t} ({}).**\n",
        pct(h, t)
    );
    per_via(s, q);
    s.push_str(
        "| Fråga | Via | Resultat | Citering (träff) | Förväntat |\n|---|---|---|---|---|\n",
    );
    for r in &q.results {
        let cite = match &r.outcome {
            Outcome::Hit(h) => h.citation(),
            Outcome::WrongSource(hs) | Outcome::WrongLocation(hs) => {
                hs.first().map(|h| h.citation()).unwrap_or_default()
            }
            Outcome::KeywordNotFound { .. } => "–".to_owned(),
        };
        let expected = match &r.question.expected_loc {
            Some(l) => format!("{} ({l})", r.question.expected_source),
            None => r.question.expected_source.clone(),
        };
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {} |",
            r.question.id,
            r.question.via,
            r.outcome.label(),
            cell(&cite),
            cell(&expected)
        );
    }
    s.push('\n');
    let misses: Vec<_> = q.misses().collect();
    if misses.is_empty() {
        s.push_str("Inga missar.\n\n");
    } else {
        s.push_str("Missar:\n\n");
        for m in misses {
            let _ = writeln!(
                s,
                "- **{}** ({}, {}): {} – {}",
                m.question.id,
                m.question.via,
                m.outcome.label(),
                cell(&m.question.question),
                cell(&m.miss_reason().unwrap_or_default())
            );
        }
        s.push('\n');
    }
}

fn per_via(s: &mut String, q: &QuestionResults) {
    s.push_str("| Via | Träffar | Andel |\n|---|---|---|\n");
    for (via, (h, t)) in q.per_via() {
        let _ = writeln!(s, "| {via} | {h}/{t} | {} |", pct(h, t));
    }
    s.push('\n');
}

fn invariants(s: &mut String, c: &CombinationResult) {
    s.push_str("### Invarianter\n\n");
    match &c.invariants {
        Ok(()) => s.push_str("`invariants::check` på `DST`: alla invarianter håller.\n\n"),
        Err(errors) => {
            let _ = writeln!(s, "`invariants::check` på `DST`: {} brott.\n", errors.len());
            for e in errors.iter().take(50) {
                let _ = writeln!(s, "- {}", cell(e));
            }
            s.push('\n');
        }
    }
}

fn observations(s: &mut String, c: &CombinationResult) {
    s.push_str("### Iakttagelser (automatiska)\n\n");
    s.push_str("Tabeller = Markdown-tabeller, Markörer = `docmirror:loc`, Bildtext = bildtextblock, å/ä/ö = antal tecken i innehållet (utan frontmatter och källrad), Misstänkta = tecken som tyder på trasig kodning (`Ã¥`-mönster, U+FFFD, kombinerande ring/trema).\n\n");
    s.push_str("| Källa | Filtyp | Status | Tabeller | Markörer | Bildtext | å/ä/ö | Misstänkta |\n|---|---|---|---|---|---|---|---|\n");
    let (mut tables, mut markers, mut blocks, mut sw, mut sus) = (0, 0, 0, 0, 0);
    for d in &c.analysis.docs {
        let Some(f) = &d.facts else {
            let _ = writeln!(
                s,
                "| {} | {} | {} | – | – | – | – | – |",
                cell(&d.record.source_path),
                cell(&d.record.filetype),
                status_name(d.record.status)
            );
            continue;
        };
        tables += f.tables;
        markers += f.loc_markers;
        blocks += f.image_text_blocks;
        sw += f.swedish_chars;
        sus += f.suspicious_chars;
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            cell(&d.record.source_path),
            cell(&d.record.filetype),
            status_name(d.record.status),
            f.tables,
            f.loc_markers,
            f.image_text_blocks,
            f.swedish_chars,
            f.suspicious_chars
        );
    }
    let _ = writeln!(
        s,
        "| **totalt** | | | {tables} | {markers} | {blocks} | {sw} | {sus} |\n"
    );
    if !c.swedish_keywords.is_empty() {
        let found = c.swedish_keywords.iter().filter(|k| k.2).count();
        let _ = writeln!(
            s,
            "Sökord med å/ä/ö som står ordagrant (skiftlägeskänsligt) i förväntad källas `.md`: **{found} av {}**.",
            c.swedish_keywords.len()
        );
        let missing: Vec<String> = c
            .swedish_keywords
            .iter()
            .filter(|k| !k.2)
            .map(|(q, k, _)| format!("{q}: \"{k}\""))
            .collect();
        if !missing.is_empty() {
            let _ = writeln!(s, " Saknas: {}.", cell(&missing.join(", ")));
        }
        s.push('\n');
    }
    let vector_failed = c
        .analysis
        .assets
        .iter()
        .filter(|a| {
            a.mode == AssetMode::Raster && a.status == crate::index::AssetStatus::VectorFailed
        })
        .count();
    if vector_failed > 0 {
        let _ = writeln!(
            s,
            "{vector_failed} diagram kunde inte vektoriseras och ligger kvar som originalraster.\n"
        );
    }
}

fn manual_notes(s: &mut String) {
    s.push_str("## Iakttagelser (manuella)\n\n");
    s.push_str("Fylls i vid granskning av `.md`-filerna och bilderna ovan.\n\n");
    for h in ["Tabeller", "Formler", "Svensk text", "Flerkolumnslayout"] {
        let _ = writeln!(s, "### {h}\n\n_Ej ifyllt._\n");
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::config::{DoclingBackend, VlmModel};
    use crate::evaluate::metrics::{DocAnalysis, DstAnalysis, md_facts};
    use crate::evaluate::questions::{Hit, Loc, Question, QuestionResult};
    use crate::evaluate::{Combination, SideBySide};
    use crate::index::{DocRecord, DocStatus, Id};
    use crate::pipeline::DocResult;

    fn id(s: &str) -> Id {
        Id::parse(s).unwrap()
    }

    fn doc(source: &str, status: DocStatus, reason: Option<&str>) -> DocRecord {
        DocRecord {
            key: id("aaaaaaaaaaaaaaaaaaaaaaaaaa"),
            source_path: source.into(),
            source_url: None,
            md: format!("{source}.md"),
            md_sha256: String::new(),
            collides_with: None,
            source_size: 1,
            source_mtime: String::new(),
            source_sha256: String::new(),
            filetype: "pdf".into(),
            route: None,
            backend: None,
            status,
            status_reason: reason.map(str::to_owned),
            pages: Some(2),
            slides: None,
            sheets: None,
            assets: Vec::new(),
            converted_at: String::new(),
            versions: Default::default(),
            needs_retry: false,
        }
    }

    fn report() -> Report {
        let q = |id: &str, via: &str| Question {
            id: id.into(),
            question: format!("Fråga {id}?"),
            keywords: vec!["ord".into()],
            expected_source: "a.pdf".into(),
            expected_loc: Some(Loc::new("page", "2")),
            via: via.into(),
        };
        let hit = Hit {
            md: "a.pdf.md".into(),
            line: 9,
            source_path: Some("a.pdf".into()),
            source_url: Some("file://srv/a.pdf".into()),
            loc: Some(Loc::new("page", "2")),
        };
        let questions = QuestionResults {
            results: vec![
                QuestionResult {
                    question: q("q01", "text"),
                    outcome: Outcome::Hit(hit.clone()),
                },
                QuestionResult {
                    question: q("q02", "ocr"),
                    outcome: Outcome::WrongLocation(vec![Hit {
                        loc: Some(Loc::new("page", "1")),
                        ..hit
                    }]),
                },
            ],
        };
        let summary = Summary {
            files: 2,
            converted: 2,
            elapsed_secs: 2.0,
            pages: 4,
            documents: vec![
                DocResult {
                    source_path: "a.pdf".into(),
                    filetype: "pdf".into(),
                    route: Some("native".into()),
                    status: DocStatus::Ok,
                    pages: 2,
                    images: 1,
                    elapsed_secs: 1.0,
                },
                DocResult {
                    source_path: "b.pdf".into(),
                    filetype: "pdf".into(),
                    route: Some("native".into()),
                    status: DocStatus::Partial,
                    pages: 2,
                    images: 0,
                    elapsed_secs: 3.0,
                },
            ],
            ..Summary::default()
        };
        let analysis = DstAnalysis {
            docs: vec![
                DocAnalysis {
                    record: doc("a.pdf", DocStatus::Ok, None),
                    facts: Some(md_facts("---\n---\n| a |\n| --- |\n| ö |\n")),
                },
                DocAnalysis {
                    record: doc("b.pdf", DocStatus::Partial, Some("1 bild")),
                    facts: None,
                },
            ],
            ..DstAnalysis::default()
        };
        Report {
            generated_at: "2026-12-10T14:03:22Z".into(),
            src: "/src".into(),
            dst: PathBuf::from("/dst"),
            questions_file: Some(PathBuf::from("/config/questions.jsonl")),
            image_dir: "eval-2026-12-10".into(),
            no_convert: false,
            convert_flags: vec!["--force"],
            notes: vec!["GPU-modeller saknades.".into()],
            fonts: 0,
            combos: vec![CombinationResult {
                combo: Combination {
                    backend: DoclingBackend::Rs,
                    model: VlmModel::M500,
                    label: "rs-500m".into(),
                    dst: PathBuf::from("/dst"),
                    state_dir: PathBuf::from("/state"),
                },
                vlm_enabled: false,
                svg_enabled: false,
                summary: Some(summary),
                error: None,
                analysis,
                questions: Some(questions),
                swedish_keywords: vec![("q01".into(), "Åsa".into(), false)],
                invariants: Ok(()),
                images: Vec::<SideBySide>::new(),
            }],
        }
    }

    #[test]
    fn fr21_report_has_all_sections() {
        let md = render(&report());
        for heading in [
            "# Utvärdering av docmirror 2026-12-10",
            "## Sammanfattning",
            "## Kombination `rs-500m`",
            "### Tid och genomströmning",
            "### Status",
            "### SVG",
            "### Bilder sida vid sida",
            "### Sök- och spårbarhetstest",
            "### Invarianter",
            "### Iakttagelser (automatiska)",
            "## Iakttagelser (manuella)",
            "### Tabeller",
            "### Formler",
            "### Svensk text",
            "### Flerkolumnslayout",
        ] {
            assert!(md.contains(heading), "missing {heading:?}:\n{md}");
        }
        assert!(md.contains("> **Obs:** GPU-modeller saknades."));
        assert!(md.contains("`convert --force` i processen"));
    }

    #[test]
    fn fr21_report_numbers() {
        let md = render(&report());
        // Sammanfattningsraden: 2 dokument, 1 ok, 1 partial, frågor 1/2.
        assert!(
            md.contains("| `rs-500m` | av | av | 2 | 1 | 1 | 0 | 0 | 1/2 (50 %) | håller |"),
            "{md}"
        );
        // Per filtyp: 2 pdf, 4 sidor, 1 bild, 4 s summa, 2 s medel, 0,5 filer/s.
        assert!(
            md.contains("| pdf | 2 | 4 | 1 | 4,00 | 2,00 | 0,50 | 1,00 | 0,25 |"),
            "{md}"
        );
        assert!(md.contains("| ok | 1 | 50 % |"));
        assert!(md.contains("| b.pdf | partial | 1 bild |"));
        // Frågor: per via, citering och miss med orsak.
        assert!(md.contains("| text | 1/1 | 100 % |"));
        assert!(md.contains("| ocr | 0/1 | 0 % |"));
        assert!(
            md.contains("| q01 | text | träff | file://srv/a.pdf (sida 2) | a.pdf (sida 2) |"),
            "{md}"
        );
        assert!(md.contains("- **q02** (ocr, fel läge)"));
        assert!(md.contains("wrong location (expected sida 2)"));
        // Iakttagelser: tabell och ö räknade, svenskt sökord som saknas.
        assert!(
            md.contains("| a.pdf | pdf | ok | 1 | 0 | 0 | 1 | 0 |"),
            "{md}"
        );
        assert!(md.contains("**0 av 1**"));
        assert!(md.contains("q01: \"Åsa\""));
        assert!(md.contains("Inga assets i `DST`."));
    }

    #[test]
    fn number_formatting() {
        assert_eq!(num(1.5, 2), "1,50");
        assert_eq!(pct(1, 3), "33 %");
        assert_eq!(pct(0, 0), "–");
        assert_eq!(bytes(2048), "2,0 KiB");
        assert_eq!(cell("a|b\nc"), "a\\|b c");
    }
}
