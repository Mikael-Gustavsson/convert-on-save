//! VLM-vägen mot riktiga tjänster (FR-07, WP6). Ignoreras som standard.
//!
//! - `vlm_mock_live`: riktig `docling-rs-serve` → `mock-openai` (granite-läget, under
//!   nätverksnamnet `granite-vlm`). Körs utan GPU med tjänsten `itest-mock`:
//!
//!   ```sh
//!   docker compose --profile mock run --rm itest-mock
//!   docker compose --profile mock down
//!   ```
//!
//! - `gpu_live_granite`/`cpu_live_granite`: riktig `docling-rs-serve` → riktig Granite
//!   (vLLM på GPU, eller `granite-cpu` i profilen `cpu-vlm`; WP10). GPU-varianten
//!   kräver en NVIDIA-GPU och nedladdade vikter (`fetch-models`):
//!
//!   ```sh
//!   docker compose --profile gpu up -d docling granite-vlm
//!   docker compose --profile dev run --rm --no-deps \
//!     -e DOCLING_URL=http://docling:5001 -e VLM_URL=http://granite-vlm:8000/v1 \
//!     -e DOCMIRROR_VLM_MODEL=500m itest \
//!     cargo test --locked --test vlm_live -- --ignored gpu_live_granite --nocapture
//!   ```
//!
//!   (`itest` måste då nå nätverket `backend`, vilket den gör.)
//!
//! Båda konverterar `tests/fixtures/corpus/avtal/skannat-avtal.pdf` (två skannade sidor
//! utan textlager) med hela pipelinen och kontrollerar att den gick VLM-vägen.

#![allow(clippy::unwrap_used)]

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::fixtures;
use docmirror::cli::default_services;
use docmirror::clients::gate::ModelGate;
use docmirror::clients::http::HttpService;
use docmirror::clients::openai;
use docmirror::config::{Config, GateBackend, VlmModel};
use docmirror::invariants;
use docmirror::pipeline::{self, RunOptions, Summary};

fn env_or(name: &str, default: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_owned())
}

fn model_from_env() -> VlmModel {
    match env_or("DOCMIRROR_VLM_MODEL", "500m").as_str() {
        "2b" => VlmModel::B2,
        _ => VlmModel::M500,
    }
}

struct Env {
    _tmp: tempfile::TempDir,
    src: PathBuf,
    dst: PathBuf,
    state: PathBuf,
}

fn scanned_env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    fs::create_dir_all(src.join("avtal")).unwrap();
    fs::copy(
        fixtures().join("corpus/avtal/skannat-avtal.pdf"),
        src.join("avtal/skannat-avtal.pdf"),
    )
    .unwrap();
    Env {
        dst: tmp.path().join("dst"),
        state: tmp.path().join("state"),
        src,
        _tmp: tmp,
    }
}

fn config(state: &Path, model: VlmModel) -> Config {
    let mut c = Config {
        state_dir: state.to_path_buf(),
        ..Config::default()
    };
    c.docling.url = env_or("DOCLING_URL", "http://docling:5001");
    c.vlm.url = env_or("VLM_URL", "http://granite-vlm:8000/v1");
    c.vlm.model = model;
    c.svg.enabled = false;
    c
}

fn run(env: &Env, cfg: &Config) -> Result<Summary, String> {
    let services = default_services(cfg).unwrap();
    let opts = RunOptions {
        src: env.src.to_str().unwrap().to_owned(),
        dst: env.dst.clone(),
        ..RunOptions::default()
    };
    pipeline::run_blocking(&opts, cfg, &services).map_err(|e| e.to_string())
}

/// Kör den skannade PDF:en och returnerar dess `.md`; kontrollerar route och versioner.
fn convert_scanned(env: &Env, model: VlmModel) -> String {
    let cfg = config(&env.state, model);
    let summary = run(env, &cfg).unwrap();
    eprintln!("{}", summary.to_human());
    assert!(summary.failed.is_empty(), "{:?}", summary.failed);
    let md = fs::read_to_string(env.dst.join("avtal/skannat-avtal.pdf.md")).unwrap();
    eprintln!("{md}");
    assert!(md.contains("route: \"vlm\""), "{md}");
    assert!(
        md.contains(&format!("\"vlm_model\": \"{}\"", model.repo_id())),
        "{md}"
    );
    assert!(
        md.contains(&format!("\"vlm_model_revision\": \"{}\"", model.revision())),
        "{md}"
    );
    let index = fs::read_to_string(env.dst.join("_index.jsonl")).unwrap();
    assert!(index.contains("\"route\":\"vlm\""), "{index}");
    if let Err(e) = invariants::check(&env.dst) {
        panic!("invariants: {e:?}");
    }
    // Andra körningen konverterar ingenting.
    assert_eq!(run(env, &cfg).unwrap().converted, 0);
    md
}

#[test]
#[ignore = "requires docling + mock-openai (docker compose --profile mock run --rm itest-mock)"]
fn vlm_mock_live() {
    let model = model_from_env();
    // Fel modell: körningen avbryts innan något skrivs.
    let wrong = match model {
        VlmModel::M500 => VlmModel::B2,
        VlmModel::B2 => VlmModel::M500,
    };
    let env = scanned_env();
    let err = run(&env, &config(&env.state, wrong)).unwrap_err();
    assert!(err.contains("VLM model check failed"), "{err}");
    assert!(!env.dst.join("avtal").exists());

    let env = scanned_env();
    let md = convert_scanned(&env, model);
    assert!(md.contains("VLM-MOCK"), "{md}");
    assert!(
        md.contains("Göteborgs hamn är Nordens största hamn"),
        "{md}"
    );
    assert!(md.contains("status: \"ok\""), "{md}");
    // WP10: mocken svarar som riktig Granite (tom prov), sidmarkörerna kommer från
    // konverteringen sida för sida.
    assert!(md.contains("<!-- docmirror:loc page=1 -->"), "{md}");
    assert!(md.contains("<!-- docmirror:loc page=2 -->"), "{md}");
}

#[test]
#[ignore = "requires an NVIDIA GPU: docling + granite-vlm (profile gpu)"]
fn gpu_live_granite() {
    real_granite();
}

/// WP11.2: vLLM:s sömnläge på GPU. Tjänsterna startas med sömnläget påslaget:
///
/// ```sh
/// MODEL_GATE=vllm-sleep docker compose --profile gpu up -d docling granite-vlm svg-worker
/// docker compose --profile dev run --rm --no-deps -e DOCLING_URL=http://docling:5001 \
///   -e VLM_URL=http://granite-vlm:8000/v1 -e SVG_URL=http://svg-worker:8000/v1 itest \
///   cargo test --locked --test vlm_live -- --ignored gpu_live_sleep --nocapture
/// ```
///
/// Kontrollerar för båda tjänsterna att de går att söva och väcka, att `/v1/models`
/// svarar under sömn (modellkontrollen före körningen förutsätter det) och hur lång
/// väckningen är, och sedan att en konvertering väcker en sövd `granite-vlm`.
#[test]
#[ignore = "requires an NVIDIA GPU: docling + granite-vlm + svg-worker with MODEL_GATE=vllm-sleep"]
fn gpu_live_sleep() {
    let env = scanned_env();
    let mut cfg = config(&env.state, model_from_env());
    cfg.svg.enabled = true;
    cfg.svg.url = env_or("SVG_URL", "http://svg-worker:8000/v1");
    for gate in [&mut cfg.vlm.gate, &mut cfg.svg.gate] {
        gate.backend = GateBackend::VllmSleep;
        gate.idle_secs = 0;
        gate.wake_timeout_secs = 300;
    }
    let vlm = ModelGate::vlm(&cfg).unwrap().unwrap();
    let svg = ModelGate::svg(&cfg).unwrap().unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    for (gate, url) in [(&vlm, cfg.vlm.url.clone()), (&svg, cfg.svg.url.clone())] {
        rt.block_on(async {
            assert!(
                gate.sleep_now().await.unwrap(),
                "{} did not go to sleep",
                gate.service()
            );
            let http = HttpService::new(
                gate.service(),
                &cfg.http,
                std::time::Duration::from_secs(10),
                1,
            )
            .unwrap();
            let models = openai::served_models(&http, &url).await.unwrap();
            eprintln!("{} asleep, serves {models:?}", gate.service());
            let started = std::time::Instant::now();
            drop(gate.ensure_ready().await.unwrap());
            eprintln!("{} woke up in {:?}", gate.service(), started.elapsed());
        });
    }

    // En sövd granite-vlm väcks av pipelinen.
    assert!(rt.block_on(vlm.sleep_now()).unwrap());
    drop(rt);
    cfg.svg.enabled = false;
    let summary = run(&env, &cfg).unwrap();
    eprintln!("{}", summary.to_human());
    assert!(summary.failed.is_empty(), "{:?}", summary.failed);
    let md = fs::read_to_string(env.dst.join("avtal/skannat-avtal.pdf.md")).unwrap();
    assert!(md.contains("route: \"vlm\""), "{md}");
    assert!(md.contains("status: \"ok\""), "{md}");
    assert!(
        !md.contains("VLM-MOCK"),
        "mock answered instead of granite-vlm"
    );
}

/// Samma kontroll mot Granite på CPU (profilen `cpu-vlm`, WP10):
///
/// ```sh
/// docker compose --profile cpu-vlm up -d docling granite-cpu
/// docker compose --profile dev run --rm --no-deps -e DOCLING_URL=http://docling:5001 \
///   -e VLM_URL=http://granite-vlm:8000/v1 itest \
///   cargo test --locked --test vlm_live -- --ignored cpu_live_granite --nocapture
/// ```
#[test]
#[ignore = "requires the cpu-vlm profile: docling + granite-cpu (slow, ~1 min)"]
fn cpu_live_granite() {
    real_granite();
}

/// Riktig Granite Docling V2: text från båda sidorna, `page=1`/`page=2` (WP10) och
/// svenska tecken.
fn real_granite() {
    let env = scanned_env();
    let md = convert_scanned(&env, model_from_env());
    assert!(
        !md.contains("VLM-MOCK"),
        "mock answered instead of granite-vlm"
    );
    assert!(md.contains("status: \"ok\""), "{md}");
    // Text från båda sidorna av den skannade PDF:en (svensk kvalitet rapporteras i
    // utvärderingen; här bara ASCII-delar som även en svag svensk modell bör klara).
    for word in ["Storgatan", "18 400", "Sundsvall"] {
        assert!(md.contains(word), "{word} missing:\n{md}");
    }
    let p1 = md
        .find("<!-- docmirror:loc page=1 -->")
        .expect("page=1 marker");
    let p2 = md
        .find("<!-- docmirror:loc page=2 -->")
        .expect("page=2 marker");
    let storgatan = md.find("Storgatan").unwrap_or(0);
    let sundsvall = md.find("Sundsvall").unwrap_or(0);
    assert!(p1 < storgatan && storgatan < p2 && p2 < sundsvall, "{md}");
}
