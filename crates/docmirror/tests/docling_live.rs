//! Integrationstester mot en riktig `docling-rs-serve` (FR-05, FR-08, FR-11). Ignoreras
//! som standard; körs med compose-tjänsten `itest` (profilen `dev`), som startar
//! `docling` och sätter `DOCLING_URL`:
//!
//! ```sh
//! docker compose --profile dev run --rm itest
//! ```
//!
//! Korpusen konverteras med hela pipelinen (`cli::default_services`, utan VLM och SVG),
//! och varje fråga i `tests/fixtures/questions.jsonl` kontrolleras: alla sökord ska stå
//! på samma rad i förväntad `.md`, och närmaste `docmirror:loc`-markör ovanför raden
//! ska vara det förväntade läget (ingen markör när `expected_loc` är `null`).

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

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

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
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

fn copy_dir(from: &Path, to: &Path) {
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

/// Resultatet för en fråga: `Ok(())` eller orsaken till missen.
fn check_question(dst: &Path, q: &serde_json::Value) -> Result<(), String> {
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

    let questions = fs::read_to_string(fixtures().join("questions.jsonl")).unwrap();
    let mut per_via: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut misses = Vec::new();
    for line in questions.lines().filter(|l| !l.trim().is_empty()) {
        let q: serde_json::Value = serde_json::from_str(line).unwrap();
        let via = q["via"].as_str().unwrap().to_owned();
        let entry = per_via.entry(via).or_default();
        entry.1 += 1;
        match check_question(&dst, &q) {
            Ok(()) => entry.0 += 1,
            Err(why) => misses.push(format!("{}: {why}", q["id"].as_str().unwrap())),
        }
    }
    for (via, (hit, total)) in &per_via {
        eprintln!("{via}: {hit}/{total}");
    }
    for m in &misses {
        eprintln!("MISS {m}");
    }
    assert!(misses.is_empty(), "{misses:#?}");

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
