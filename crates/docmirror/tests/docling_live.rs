//! Integrationstester mot en riktig `docling-rs-serve` (FR-05, FR-08, FR-11). Ignoreras
//! som standard; körs med compose-tjänsten `itest` (profilen `dev`), som startar
//! `docling` och sätter `DOCLING_URL`:
//!
//! ```sh
//! docker compose --profile dev run --rm itest
//! ```
//!
//! Korpusen konverteras med hela pipelinen (`cli::default_services`, utan VLM och SVG),
//! och varje fråga i `tests/fixtures/questions.jsonl` kontrolleras ([`common`]): alla
//! sökord ska stå på samma rad i förväntad `.md`, och närmaste `docmirror:loc`-markör
//! ovanför raden ska vara det förväntade läget (ingen markör när `expected_loc` är
//! `null`).

#![allow(clippy::unwrap_used)]

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{check_questions, copy_dir, fixtures};
use docmirror::cli::default_services;
use docmirror::clients::docling::{ConvertRequest, DoclingClient, DoclingError};
use docmirror::config::Config;
use docmirror::converters::ConvertOptions;
use docmirror::invariants;
use docmirror::model::Route;
use docmirror::pipeline::{self, RunOptions};

fn docling_url() -> String {
    std::env::var("DOCLING_URL").unwrap_or_else(|_| "http://docling:5001".to_owned())
}

fn config(state: &Path) -> Config {
    let mut c = Config {
        state_dir: state.to_path_buf(),
        workers: 4,
        ..Config::default()
    };
    c.docling.url = docling_url();
    c.vlm.enabled = false;
    c.svg.enabled = false;
    c
}

#[tokio::test]
#[ignore = "requires docling-rs-serve (docker compose --profile dev run --rm itest)"]
async fn docling_live_ready_and_unknown_format() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = config(tmp.path());
    let client = DoclingClient::from_config(&cfg).unwrap();
    client.ready().await.unwrap();
    let opts = ConvertOptions::from_config(&cfg, Route::Native);
    let dwg = fs::read(fixtures().join("corpus/övrigt/ritning.dwg")).unwrap();
    let err = client
        .convert(&ConvertRequest::new(dwg, "dwg", &opts))
        .await
        .unwrap_err();
    assert!(matches!(err, DoclingError::Unsupported(_)), "{err}");
}

#[test]
#[ignore = "requires docling-rs-serve (docker compose --profile dev run --rm itest)"]
fn docling_live_corpus_questions() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    let dst = tmp.path().join("dst");
    copy_dir(&fixtures().join("corpus"), &src);
    let cfg = config(&tmp.path().join("state"));
    let services = default_services(&cfg).unwrap();
    let opts = RunOptions {
        src: src.to_str().unwrap().to_owned(),
        dst: dst.clone(),
        ..RunOptions::default()
    };
    let summary = pipeline::run_blocking(&opts, &cfg, &services).unwrap();
    eprintln!("{}", summary.to_human());
    assert!(summary.failed.is_empty(), "{:?}", summary.failed);
    if let Err(e) = invariants::check(&dst) {
        panic!("invariants: {e:?}");
    }

    let report = check_questions(&dst);
    report.print();
    assert!(report.misses.is_empty(), "{:#?}", report.misses);

    // Andra körningen konverterar ingenting.
    let again = pipeline::run_blocking(&opts, &cfg, &services).unwrap();
    assert_eq!(again.converted, 0);
}

/// Kontroll av invarianterna för ett befintligt `DST` (t.ex. efter en körning med
/// runtime-avbilden): `DOCMIRROR_CHECK_DST=/dst cargo test -- --ignored check_dst_from_env`.
#[test]
#[ignore = "requires DOCMIRROR_CHECK_DST"]
fn check_dst_from_env() {
    let dst = PathBuf::from(std::env::var("DOCMIRROR_CHECK_DST").unwrap());
    if let Err(e) = invariants::check(&dst) {
        panic!("invariants violated:\n{}", e.join("\n"));
    }
}

/// Invarianter **och** alla frågor i `questions.jsonl` mot ett befintligt `DST` (e2e
/// med runtime-avbilden): `DOCMIRROR_CHECK_DST=/e2e cargo test --test docling_live --
/// --ignored questions_from_env --nocapture`. Med `DOCMIRROR_EXPECT_MISSES=q07,q08`
/// godtas just de missarna (t.ex. skannat innehåll som mock-VLM:en ersatt).
#[test]
#[ignore = "requires DOCMIRROR_CHECK_DST"]
fn questions_from_env() {
    let dst = PathBuf::from(std::env::var("DOCMIRROR_CHECK_DST").unwrap());
    if let Err(e) = invariants::check(&dst) {
        panic!("invariants violated:\n{}", e.join("\n"));
    }
    let report = check_questions(&dst);
    report.print();
    let allowed: Vec<String> = std::env::var("DOCMIRROR_EXPECT_MISSES")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let unexpected: Vec<&String> = report
        .misses
        .iter()
        .filter(|m| !allowed.iter().any(|id| m.starts_with(&format!("{id} "))))
        .collect();
    assert!(unexpected.is_empty(), "{unexpected:#?}");
}
