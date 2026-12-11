//! VLM-vägen genom hela pipelinen (FR-07, WP6), in-process: Docling mockas med
//! `wiremock` (fixtures från riktig docling-rs-serve) och `granite-vlm` med
//! `mock-openai` på en lokal port.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use docmirror::cli::default_services;
use docmirror::clients::docling::VlmCheck;
use docmirror::clients::http::HttpService;
use docmirror::clients::openai::{self, ModelCheckError};
use docmirror::config::{Config, HttpConfig, VlmModel};
use docmirror::converters::{
    BoxFuture, ConvertError, ConvertOptions, Converter, ConverterRegistry, MockConverter,
    SourceFile, UnsupportedConverter,
};
use docmirror::images::RasterProcessor;
use docmirror::invariants;
use docmirror::model::ConvertedDocument;
use docmirror::pipeline::{self, RunOptions, Services};
use mock_openai::{MockConfig, Mode};
use wiremock::matchers::{method, path};
use wiremock::{Match, Mock, MockServer, Request, ResponseTemplate};

/// Multipart-fält i en kropp med binära byte (`body_string_contains` kräver UTF-8).
struct FormField(&'static str, &'static str);

impl Match for FormField {
    fn matches(&self, request: &Request) -> bool {
        String::from_utf8_lossy(&request.body)
            .contains(&format!("name=\"{}\"\r\n\r\n{}\r\n", self.0, self.1))
    }
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn http_config() -> HttpConfig {
    HttpConfig {
        connect_timeout_secs: 1,
        max_retries: 1,
        backoff_initial_ms: 10,
        backoff_max_ms: 20,
        extra_ca_file: None,
    }
}

/// Startar `mock-openai` i granite-läget med given serverad modell.
async fn start_granite(served: &str) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut cfg = MockConfig::new(Mode::Granite);
    cfg.served_model = served.to_owned();
    tokio::spawn(mock_openai::serve(listener, cfg));
    addr
}

fn vlm_http() -> HttpService {
    HttpService::new(
        "granite-vlm",
        &http_config(),
        std::time::Duration::from_secs(5),
        1,
    )
    .unwrap()
}

#[tokio::test]
async fn wp6_served_model_check_against_mock_openai() {
    let addr = start_granite("ibm-granite/granite-docling-v2-500m").await;
    let base = format!("http://{addr}/v1");
    assert_eq!(
        openai::served_models(&vlm_http(), &base).await.unwrap(),
        vec!["ibm-granite/granite-docling-v2-500m".to_owned()]
    );
    VlmCheck::new(vlm_http(), &base, VlmModel::M500)
        .run()
        .await
        .unwrap();
    let err = VlmCheck::new(vlm_http(), &base, VlmModel::B2)
        .run()
        .await
        .unwrap_err();
    assert!(matches!(err, ModelCheckError::WrongModel { .. }), "{err}");
    let msg = err.to_string();
    assert!(msg.contains("ibm-granite/granite-docling-v2-2b"), "{msg}");
    assert!(msg.contains("GRANITE_MODEL=2b"), "{msg}");

    // 2B serverad, 2B förväntad.
    let addr2 = start_granite("ibm-granite/granite-docling-v2-2b").await;
    VlmCheck::new(vlm_http(), &format!("http://{addr2}/v1/"), VlmModel::B2)
        .run()
        .await
        .unwrap();

    // Ingen tjänst: anslutningsfel.
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let err = VlmCheck::new(
        vlm_http(),
        &format!("http://127.0.0.1:{port}/v1"),
        VlmModel::M500,
    )
    .run()
    .await
    .unwrap_err();
    assert!(matches!(err, ModelCheckError::Http(_)), "{err}");
}

#[tokio::test]
async fn wp6_models_endpoint_errors() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not json"))
        .mount(&server)
        .await;
    let err = openai::served_models(&vlm_http(), &format!("{}/v1", server.uri()))
        .await
        .unwrap_err();
    assert!(matches!(err, ModelCheckError::Invalid { .. }), "{err}");
    let err = openai::served_models(&vlm_http(), &format!("{}/x", server.uri()))
        .await
        .unwrap_err();
    assert!(
        matches!(err, ModelCheckError::Status { status: 404, .. }),
        "{err}"
    );
}

/// Docling-mock: `/ready`, native-svaret för den skannade PDF:en (OCR:ade sidor) och
/// VLM-svaret (DocLang från mocken, tolkat av riktig docling-rs).
async fn docling_mock() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/ready"))
        .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"status":"ready"}"#))
        .mount(&server)
        .await;
    let fixture = |name: &str| fs::read(fixtures().join("docling-responses").join(name)).unwrap();
    Mock::given(method("POST"))
        .and(path("/v1/convert"))
        .and(FormField("pipeline", "vlm"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(fixture("vlm-mock-scanned.json"), "application/json"),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/convert"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(fixture("corpus/skannat-avtal.json"), "application/json"),
        )
        .with_priority(5)
        .mount(&server)
        .await;
    server
}

struct Env {
    _tmp: tempfile::TempDir,
    src: PathBuf,
    dst: PathBuf,
    config: Config,
}

/// Källträd med bara den skannade PDF:en.
fn env(docling: &str, vlm_url: &str, model: VlmModel) -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    fs::create_dir_all(src.join("avtal")).unwrap();
    fs::copy(
        fixtures().join("corpus/avtal/skannat-avtal.pdf"),
        src.join("avtal/skannat-avtal.pdf"),
    )
    .unwrap();
    let mut config = Config {
        state_dir: tmp.path().join("state"),
        http: http_config(),
        ..Config::default()
    };
    config.docling.url = docling.to_owned();
    config.vlm.url = vlm_url.to_owned();
    config.vlm.model = model;
    config.svg.enabled = false;
    Env {
        dst: tmp.path().join("dst"),
        src,
        config,
        _tmp: tmp,
    }
}

impl Env {
    fn opts(&self) -> RunOptions {
        RunOptions {
            src: self.src.to_str().unwrap().to_owned(),
            dst: self.dst.clone(),
            ..RunOptions::default()
        }
    }

    fn md(&self) -> String {
        fs::read_to_string(self.dst.join("avtal/skannat-avtal.pdf.md")).unwrap()
    }
}

/// Kör pipelinen i en egen tråd (run_blocking skapar en egen runtime).
async fn run(env: &Env) -> Result<pipeline::Summary, String> {
    let (opts, config) = (env.opts(), env.config.clone());
    tokio::task::spawn_blocking(move || {
        let services = default_services(&config).unwrap();
        pipeline::run_blocking(&opts, &config, &services).map_err(|e| e.to_string())
    })
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn fr07_scanned_pdf_is_routed_to_vlm_with_model_and_versions() {
    let docling = docling_mock().await;
    let granite = start_granite("ibm-granite/granite-docling-v2-500m").await;
    let env = env(
        &docling.uri(),
        &format!("http://{granite}/v1"),
        VlmModel::M500,
    );
    let s = run(&env).await.unwrap();
    assert_eq!(s.converted, 1);
    assert_eq!(s.by_status.get("ok"), Some(&1), "{s:?}");

    let md = env.md();
    assert!(md.contains("route: \"vlm\""), "{md}");
    assert!(
        md.contains("\"vlm_model\": \"ibm-granite/granite-docling-v2-500m\""),
        "{md}"
    );
    assert!(
        md.contains("\"vlm_model_revision\": \"5c755096c2bda47ca448794fb842f758dd959a58\""),
        "{md}"
    );
    assert!(md.contains("Göteborgs hamn är Nordens största."), "{md}");
    assert!(md.contains("<!-- docmirror:loc page=1 -->"), "{md}");
    // WP10: VLM-vägen sida för sida (native-passet gav 2 sidor), så även page=2.
    assert!(md.contains("<!-- docmirror:loc page=2 -->"), "{md}");
    let index = fs::read_to_string(env.dst.join("_index.jsonl")).unwrap();
    assert!(index.contains("\"route\":\"vlm\""), "{index}");
    invariants::check(&env.dst).unwrap();

    // Docling fick först native, sedan pipeline=vlm med vlm_model och pages=N-N per sida.
    let bodies: Vec<String> = docling
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == "/v1/convert")
        .map(|r| String::from_utf8_lossy(&r.body).into_owned())
        .collect();
    assert_eq!(bodies.len(), 3);
    assert!(!bodies[0].contains("name=\"pipeline\""));
    assert!(!bodies[0].contains("name=\"vlm_model\""));
    assert!(
        bodies[1].contains("name=\"vlm_model\"\r\n\r\nibm-granite/granite-docling-v2-500m\r\n")
    );
    assert!(bodies[2].contains("name=\"vlm_model\""));
    for pages in ["1-1", "2-2"] {
        let field = format!("name=\"pages\"\r\n\r\n{pages}\r\n");
        assert!(bodies[1..].iter().any(|b| b.contains(&field)), "{pages}");
    }

    // Andra körningen konverterar ingenting.
    assert_eq!(run(&env).await.unwrap().converted, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn wp6_wrong_model_fails_fast_before_writing() {
    let docling = docling_mock().await;
    let granite = start_granite("ibm-granite/granite-docling-v2-500m").await;
    let env = env(
        &docling.uri(),
        &format!("http://{granite}/v1"),
        VlmModel::B2,
    );
    let err = run(&env).await.unwrap_err();
    assert!(err.contains("VLM model check failed"), "{err}");
    assert!(err.contains("ibm-granite/granite-docling-v2-2b"), "{err}");
    assert!(!env.dst.join("avtal").exists());
    // Ingen konvertering skickades till Docling.
    let converts = docling
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == "/v1/convert")
        .count();
    assert_eq!(converts, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn wp6_no_vlm_skips_model_check_and_keeps_native_ocr() {
    let docling = docling_mock().await;
    // Ingen granite-vlm alls: med --no-vlm ska den inte behövas.
    let mut env = env(&docling.uri(), "http://127.0.0.1:9/v1", VlmModel::B2);
    env.config.vlm.enabled = false;
    let s = run(&env).await.unwrap();
    assert_eq!(s.by_status.get("ok"), Some(&1), "{s:?}");
    let md = env.md();
    assert!(md.contains("route: \"native\""), "{md}");
    assert!(md.contains("TILLÄGGSAVTAL NR 7"), "{md}");
    assert!(!md.contains("vlm_model"), "{md}");
}

/// VLM-konverterare som alltid misslyckas (t.ex. granite-vlm nere mitt i körningen).
struct FailingVlm;

impl Converter for FailingVlm {
    fn name(&self) -> &str {
        "failing-vlm"
    }

    fn convert<'a>(
        &'a self,
        _file: &'a SourceFile,
        _opts: &'a ConvertOptions,
    ) -> BoxFuture<'a, Result<ConvertedDocument, ConvertError>> {
        Box::pin(async { Err(ConvertError::Failed("granite-vlm svarade inte".to_owned())) })
    }
}

#[test]
fn fr07_vlm_failure_keeps_native_result_as_partial() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("skannad.pdf"), b"%PDF-1.7 skannad").unwrap();
    let config = Config {
        state_dir: tmp.path().join("state"),
        ..Config::default()
    };
    let mock = Arc::new(MockConverter::new());
    let services = Services {
        converters: ConverterRegistry {
            native: mock.clone(),
            vlm: Arc::new(FailingVlm),
            unsupported: Arc::new(UnsupportedConverter::new()),
        },
        images: Arc::new(RasterProcessor),
    };
    let dst = tmp.path().join("dst");
    let opts = RunOptions {
        src: src.to_str().unwrap().to_owned(),
        dst: dst.clone(),
        ..RunOptions::default()
    };
    let s = pipeline::run_blocking(&opts, &config, &services).unwrap();
    assert_eq!(s.by_status.get("partial"), Some(&1), "{s:?}");
    let md = fs::read_to_string(dst.join("skannad.pdf.md")).unwrap();
    assert!(md.contains("route: \"native\""), "{md}");
    assert!(md.contains("status: \"partial\""), "{md}");
    assert!(
        md.contains("VLM-vägen misslyckades: granite-vlm svarade inte"),
        "{md}"
    );
    invariants::check(&dst).unwrap();
}

/// VLM-konverterare som ger `unsupported` (docling-rs svarar 422 när alla sidor
/// misslyckas i VLM-anropet, t.ex. "model does not exist").
struct RejectingVlm;

impl Converter for RejectingVlm {
    fn name(&self) -> &str {
        "rejecting-vlm"
    }

    fn convert<'a>(
        &'a self,
        file: &'a SourceFile,
        _opts: &'a ConvertOptions,
    ) -> BoxFuture<'a, Result<ConvertedDocument, ConvertError>> {
        Box::pin(async move {
            let mut d = ConvertedDocument::unsupported(&file.filetype, "all 2 pages failed");
            d.backend = "rs".to_owned();
            Ok(d)
        })
    }
}

#[test]
fn fr07_vlm_unsupported_answer_keeps_native_result_as_partial() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("skannad.pdf"), b"%PDF-1.7 skannad").unwrap();
    let config = Config {
        state_dir: tmp.path().join("state"),
        ..Config::default()
    };
    let services = Services {
        converters: ConverterRegistry {
            native: Arc::new(MockConverter::new()),
            vlm: Arc::new(RejectingVlm),
            unsupported: Arc::new(UnsupportedConverter::new()),
        },
        images: Arc::new(RasterProcessor),
    };
    let dst = tmp.path().join("dst");
    let opts = RunOptions {
        src: src.to_str().unwrap().to_owned(),
        dst: dst.clone(),
        ..RunOptions::default()
    };
    let s = pipeline::run_blocking(&opts, &config, &services).unwrap();
    assert_eq!(s.by_status.get("partial"), Some(&1), "{s:?}");
    let md = fs::read_to_string(dst.join("skannad.pdf.md")).unwrap();
    assert!(md.contains("route: \"native\""), "{md}");
    assert!(md.contains("all 2 pages failed"), "{md}");
}
