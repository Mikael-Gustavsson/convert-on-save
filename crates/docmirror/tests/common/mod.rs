//! Gemensamt för integrationstesterna: korpus, kopiering och frågekontrollen mot
//! `tests/fixtures/questions.jsonl`.
//!
//! Frågekontrollen är ett tunt skal kring bibliotekets
//! [`docmirror::evaluate::questions`] (samma implementation som `docmirror evaluate`):
//! sökorden söks skiftlägesokänsligt på samma rad i alla `.md` i `DST`, träffen löses
//! upp till källa (frontmatter) och läge (närmaste `docmirror:loc`-markör ovanför).
//! Används av `docling_live_corpus_questions`, `questions_from_env` (ett befintligt
//! `DST`) och VLM-/SVG-testerna.

#![allow(dead_code, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use docmirror::evaluate::questions;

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
    let qs = questions::load(&fixtures().join("questions.jsonl")).unwrap();
    let r = questions::evaluate(dst, &qs).unwrap();
    QuestionReport {
        per_via: r.per_via(),
        misses: r
            .misses()
            .map(|m| {
                format!(
                    "{} ({}): {}",
                    m.question.id,
                    m.question.expected_source,
                    m.miss_reason().unwrap_or_default()
                )
            })
            .collect(),
    }
}
