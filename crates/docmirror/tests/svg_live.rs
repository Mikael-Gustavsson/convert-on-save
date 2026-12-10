//! SVG-vägen mot riktiga tjänster (FR-09, FR-10, FR-16, WP7). Ignoreras som standard.
//!
//! `svg_mock_live`: hela korpusen genom hela pipelinen (`cli::default_services`, VLM och
//! SVG påslagna) mot riktig `docling-rs-serve`, `mock-granite` och `mock-svg` (under
//! nätverksnamnen `granite-vlm`/`svg-worker`). Körs utan GPU med tjänsten `itest-mock`;
//! `MOCK_SVG` (samma variabel som styr `mock-svg`) väljer förväntningarna:
//!
//! ```sh
//! docker compose --profile mock run --rm itest-mock                 # MOCK_SVG=ok
//! MOCK_SVG=broken docker compose --profile mock up -d --force-recreate mock-svg
//! MOCK_SVG=broken docker compose --profile mock run --rm itest-mock
//! docker compose --profile mock down
//! ```
//!
//! - `ok`: diagrammen (`organisationsschema.png`, organisationsschemat i PPTX:en och
//!   tidplanen i DOCX:en) blir `.svg` med `<metadata>`, `fjällbild.jpg` blir raster
//!   (`photo`); `--force` skriver om alla `.md` utan att generera om någon SVG,
//!   `--force-svg` genererar om dem med samma id.
//! - `broken`: diagrammen blir `vector_failed`-raster och dokumenten `partial`.
//!
//! I båda fallen: invarianterna håller, bildtexten finns kvar (frågorna, utom q06/q07
//! där mock-VLM:en ersätter den skannade PDF:ens text) och andra körningen konverterar
//! inget.

#![allow(clippy::unwrap_used)]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::SystemTime;

use common::{check_questions, copy_dir, fixtures};
use docmirror::cli::default_services;
use docmirror::config::{Config, VlmModel};
use docmirror::index::{AssetKind, AssetMode, AssetStatus, DocStatus, Index};
use docmirror::invariants;
use docmirror::pipeline::{self, RunOptions, Summary};

fn env_or(name: &str, default: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_owned())
}

fn config(state: &Path) -> Config {
    let mut c = Config {
        state_dir: state.to_path_buf(),
        ..Config::default()
    };
    c.docling.url = env_or("DOCLING_URL", "http://docling:5001");
    c.vlm.url = env_or("VLM_URL", "http://granite-vlm:8000/v1");
    c.vlm.model = match env_or("DOCMIRROR_VLM_MODEL", "500m").as_str() {
        "2b" => VlmModel::B2,
        _ => VlmModel::M500,
    };
    c.svg.url = env_or("SVG_URL", "http://svg-worker:8000/v1");
    c
}

fn run(src: &Path, dst: &Path, cfg: &Config, force: bool, force_svg: bool) -> Summary {
    let services = default_services(cfg).unwrap();
    let opts = RunOptions {
        src: src.to_str().unwrap().to_owned(),
        dst: dst.to_path_buf(),
        force,
        force_svg,
        ..RunOptions::default()
    };
    let s = pipeline::run_blocking(&opts, cfg, &services).unwrap();
    eprintln!("{}", s.to_human());
    s
}

/// Assetet som `.md`-filen för `source` länkar till (första bilden).
fn first_asset(index: &Index, source: &str) -> docmirror::index::AssetRecord {
    let doc = index.doc_by_source(source).unwrap();
    let id = doc
        .assets
        .first()
        .unwrap_or_else(|| panic!("{source} has no asset"));
    index.asset(id).unwrap().clone()
}

fn svg_mtimes(dst: &Path, index: &Index) -> BTreeMap<String, SystemTime> {
    index
        .assets()
        .filter(|a| a.mode == AssetMode::Vector)
        .map(|a| {
            let m = fs::metadata(dst.join(&a.path)).unwrap().modified().unwrap();
            (a.key.to_string(), m)
        })
        .collect()
}

const DIAGRAMS: [&str; 3] = [
    "bilder/organisationsschema.png",
    "presentationer/Projektöversikt.pptx",
    "mötesanteckningar/protokoll-styrgrupp.docx",
];

#[test]
#[ignore = "requires docling + mock-granite + mock-svg (docker compose --profile mock run --rm itest-mock)"]
fn svg_mock_live() {
    let behavior = env_or("MOCK_SVG", "ok");
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    let dst = tmp.path().join("dst");
    copy_dir(&fixtures().join("corpus"), &src);
    let cfg = config(&tmp.path().join("state"));

    let first = run(&src, &dst, &cfg, false, false);
    assert!(first.failed.is_empty(), "{:?}", first.failed);
    if let Err(e) = invariants::check(&dst) {
        panic!("invariants: {e:?}");
    }
    let index = Index::load(&dst).unwrap();
    for a in index.assets() {
        eprintln!(
            "asset {} {:?} {:?} {:?} {}",
            a.key, a.kind, a.mode, a.status, a.path
        );
    }

    // Fotot är alltid raster, byte för byte.
    let photo = first_asset(&index, "bilder/fjällbild.jpg");
    assert_eq!(
        (photo.kind, photo.mode, photo.status),
        (AssetKind::Photo, AssetMode::Raster, AssetStatus::Ok)
    );
    assert_eq!(
        fs::read(dst.join(&photo.path)).unwrap(),
        fs::read(src.join("bilder/fjällbild.jpg")).unwrap()
    );

    for source in DIAGRAMS {
        let a = first_asset(&index, source);
        let md = fs::read_to_string(dst.join(format!("{source}.md"))).unwrap();
        assert_eq!(a.kind, AssetKind::Diagram, "{source}");
        assert!(
            md.contains(&format!("<!-- docmirror:image-text {} -->", a.key)),
            "{md}"
        );
        assert!(
            !md.contains(&format!("![{}", a.key)),
            "alt text must not be the file name"
        );
        let doc = index.doc_by_source(source).unwrap();
        match behavior.as_str() {
            "ok" => {
                assert_eq!(
                    (a.mode, a.status),
                    (AssetMode::Vector, AssetStatus::Ok),
                    "{source}"
                );
                assert!(a.path.ends_with(".svg"));
                let svg = fs::read_to_string(dst.join(&a.path)).unwrap();
                assert!(svg.contains(&format!("\"asset\":\"{}\"", a.key)), "{svg}");
                assert!(svg.contains("VLM-MOCK-SVG"), "{svg}");
                assert_eq!(doc.status, DocStatus::Ok, "{source}");
            }
            "broken" => {
                assert_eq!(
                    (a.mode, a.status),
                    (AssetMode::Raster, AssetStatus::VectorFailed),
                    "{source}"
                );
                assert_eq!(doc.status, DocStatus::Partial, "{source}");
                assert!(md.contains("status: \"partial\""), "{md}");
            }
            other => panic!("unsupported MOCK_SVG={other}"),
        }
    }
    if behavior == "broken" {
        assert!(first.images_vector_failed >= 3, "{first:?}");
    }

    // Bildtexten är oberoende av vektoriseringen.
    let report = check_questions(&dst);
    report.print();
    let unexpected: Vec<&String> = report
        .misses
        .iter()
        .filter(|m| !m.starts_with("q06 ") && !m.starts_with("q07 "))
        .collect();
    assert!(unexpected.is_empty(), "{unexpected:#?}");

    // Andra körningen konverterar ingenting.
    assert_eq!(run(&src, &dst, &cfg, false, false).converted, 0);

    if behavior == "ok" {
        // --force skriver om alla .md men genererar inga SVG:er.
        let before = svg_mtimes(&dst, &index);
        assert!(before.len() >= 3);
        let forced = run(&src, &dst, &cfg, true, false);
        assert_eq!(forced.converted, first.converted + first.unchanged);
        assert_eq!(forced.new_assets, 0);
        let after_index = Index::load(&dst).unwrap();
        assert_eq!(svg_mtimes(&dst, &after_index), before);

        // --force-svg genererar om dem med samma id.
        let regenerated = run(&src, &dst, &cfg, false, true);
        assert_eq!(regenerated.converted, forced.converted);
        let again = Index::load(&dst).unwrap();
        let after = svg_mtimes(&dst, &again);
        assert_eq!(
            after.keys().collect::<Vec<_>>(),
            before.keys().collect::<Vec<_>>()
        );
        assert!(
            after.iter().all(|(k, m)| m > &before[k]),
            "{after:?} vs {before:?}"
        );
        if let Err(e) = invariants::check(&dst) {
            panic!("invariants: {e:?}");
        }
    }
}

/// Riktig `svg-worker` (Unlimited-SVG på GPU, profilen `gpu`) för det fristående
/// organisationsschemat (FR-09, FR-10). VLM behövs inte (en PNG går native). Körs på en
/// GPU-maskin, t.ex. via `scripts/release-check.sh --gpu`:
///
/// ```sh
/// docker compose --profile gpu up -d docling svg-worker
/// docker compose --profile dev run --rm --no-deps -e DOCLING_URL=http://docling:5001 \
///   -e SVG_URL=http://svg-worker:8000/v1 itest \
///   cargo test --locked --test svg_live -- --ignored gpu_live_svg --nocapture
/// ```
#[test]
#[ignore = "requires an NVIDIA GPU: docling + svg-worker (profile gpu)"]
fn gpu_live_svg() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    let dst = tmp.path().join("dst");
    let source = "bilder/organisationsschema.png";
    fs::create_dir_all(src.join("bilder")).unwrap();
    fs::copy(fixtures().join("corpus").join(source), src.join(source)).unwrap();
    let mut cfg = config(&tmp.path().join("state"));
    cfg.vlm.enabled = false;

    let first = run(&src, &dst, &cfg, false, false);
    assert!(first.failed.is_empty(), "{:?}", first.failed);
    if let Err(e) = invariants::check(&dst) {
        panic!("invariants: {e:?}");
    }
    let index = Index::load(&dst).unwrap();
    let a = first_asset(&index, source);
    assert_eq!(a.kind, AssetKind::Diagram);
    // Ett ogiltigt modellsvar (två försök) ger vector_failed; det räknas som fel här,
    // eftersom diagrammet är enkelt. Tid och storlek rapporteras av evaluate.
    assert_eq!(
        (a.mode, a.status),
        (AssetMode::Vector, AssetStatus::Ok),
        "{a:?}"
    );
    let svg = fs::read_to_string(dst.join(&a.path)).unwrap();
    assert!(
        !svg.contains("VLM-MOCK-SVG"),
        "mock answered instead of svg-worker"
    );
    assert!(svg.contains(&format!("\"asset\":\"{}\"", a.key)), "{svg}");
    eprintln!("svg bytes: {}", svg.len());
    assert_eq!(run(&src, &dst, &cfg, false, false).converted, 0);
}
