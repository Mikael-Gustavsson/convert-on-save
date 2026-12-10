//! Gemensamt för integrationstesterna: korpus, kopiering och frågekontrollen mot
//! `tests/fixtures/questions.jsonl` (sökord på samma rad + rätt läge).
//!
//! Frågekontrollen används av `docling_live_corpus_questions`, av
//! `questions_from_env` (ett befintligt `DST`, t.ex. efter en körning med
//! runtime-avbilden) och av VLM-testerna.

#![allow(dead_code, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// `tests/fixtures/`.
pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

/// Kopierar ett katalogträd.
pub fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            fs::copy(e.path(), target).unwrap();
        }
    }
}

/// Lägesmarkörens innehåll för `expected_loc`, t.ex. `page=3`; `None` för `null`.
fn expected_marker(loc: &serde_json::Value) -> Option<String> {
    let obj = loc.as_object()?;
    let (k, v) = obj.iter().next()?;
    Some(match v {
        serde_json::Value::String(s) => format!("{k}=\"{s}\""),
        other => format!("{k}={other}"),
    })
}

/// Resultatet för en fråga: `Ok(())` eller orsaken till missen. Alla sökord ska stå på
/// samma rad i förväntad `.md`, och närmaste `docmirror:loc`-markör ovanför raden ska
/// vara det förväntade läget (ingen markör när `expected_loc` är `null`).
pub fn check_question(dst: &Path, q: &serde_json::Value) -> Result<(), String> {
    let source = q["expected_source"].as_str().unwrap();
    let keywords: Vec<&str> = q["keywords"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k.as_str().unwrap())
        .collect();
    let md = fs::read_to_string(dst.join(format!("{source}.md")))
        .map_err(|e| format!("no .md for {source}: {e}"))?;
    let mut marker: Option<String> = None;
    let mut first_hit = None;
    for line in md.lines() {
        if let Some(m) = line
            .strip_prefix("<!-- docmirror:loc ")
            .and_then(|l| l.strip_suffix(" -->"))
        {
            marker = Some(m.to_owned());
            continue;
        }
        if line.contains(keywords[0]) {
            first_hit.get_or_insert((line.to_owned(), marker.clone()));
            if keywords.iter().all(|k| line.contains(k)) {
                let expected = expected_marker(&q["expected_loc"]);
                return if marker == expected {
                    Ok(())
                } else {
                    Err(format!("location {marker:?}, expected {expected:?}"))
                };
            }
        }
    }
    Err(match first_hit {
        Some((line, _)) => format!("not all keywords {keywords:?} on one line: {line:?}"),
        None => format!("keyword {:?} not found", keywords[0]),
    })
}

/// Resultat av frågekontrollen.
#[derive(Debug, Default)]
pub struct QuestionReport {
    /// (träffar, totalt) per `via` (text, table, image-text, ocr).
    pub per_via: BTreeMap<String, (usize, usize)>,
    /// `<id> (<expected_source>): <orsak>` per miss.
    pub misses: Vec<String>,
}

impl QuestionReport {
    /// Träffar och totalt över alla frågor.
    pub fn totals(&self) -> (usize, usize) {
        self.per_via
            .values()
            .fold((0, 0), |(h, t), (h2, t2)| (h + h2, t + t2))
    }

    /// Skriver resultatet till stderr.
    pub fn print(&self) {
        for (via, (hit, total)) in &self.per_via {
            eprintln!("{via}: {hit}/{total}");
        }
        let (hit, total) = self.totals();
        eprintln!("questions: {hit}/{total}");
        for m in &self.misses {
            eprintln!("MISS {m}");
        }
    }
}

/// Kontrollerar alla frågor i `questions.jsonl` mot `dst`.
pub fn check_questions(dst: &Path) -> QuestionReport {
    let questions = fs::read_to_string(fixtures().join("questions.jsonl")).unwrap();
    let mut r = QuestionReport::default();
    for line in questions.lines().filter(|l| !l.trim().is_empty()) {
        let q: serde_json::Value = serde_json::from_str(line).unwrap();
        let via = q["via"].as_str().unwrap().to_owned();
        let entry = r.per_via.entry(via).or_default();
        entry.1 += 1;
        match check_question(dst, &q) {
            Ok(()) => entry.0 += 1,
            Err(why) => r.misses.push(format!(
                "{} ({}): {why}",
                q["id"].as_str().unwrap(),
                q["expected_source"].as_str().unwrap()
            )),
        }
    }
    r
}
