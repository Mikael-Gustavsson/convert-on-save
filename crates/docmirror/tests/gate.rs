//! Väckning och sömn av modelltjänsterna genom hela pipelinen (WP11.2): Docling mockas
//! med `wiremock`, `granite-vlm` med `mock-openai` som sover från start.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use docmirror::cli::services_and_gates;
use docmirror::clients::gate;
use docmirror::config::{Config, GateBackend, HttpConfig};
use docmirror::pipeline::{self, RunOptions};
use mock_openai::{Events, MockConfig, Mode, Recorded};
use wiremock::matchers::{method, path};
use wiremock::{Match, Mock, MockServer, Request, ResponseTemplate};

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

async fn start_granite(wake_delay_ms: u64) -> (SocketAddr, Events) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut cfg = MockConfig::new(Mode::Granite);
    cfg.start_asleep = true;
    cfg.wake_delay_ms = wake_delay_ms;
    let events = Events::default();
    tokio::spawn(mock_openai::serve_with_events(
        listener,
        cfg,
        Recorded::default(),
        events.clone(),
    ));
    (addr, events)
}

struct Env {
    _tmp: tempfile::TempDir,
    opts: RunOptions,
    config: Config,
}

fn env(docling: &str, granite: SocketAddr, wake_timeout_secs: u64) -> Env {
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
        http: HttpConfig {
            connect_timeout_secs: 1,
            max_retries: 0,
            backoff_initial_ms: 10,
            backoff_max_ms: 20,
            extra_ca_file: None,
        },
        ..Config::default()
    };
    config.docling.url = docling.to_owned();
    config.vlm.url = format!("http://{granite}/v1");
    config.vlm.gate.backend = GateBackend::VllmSleep;
    config.vlm.gate.idle_secs = 0;
    config.vlm.gate.wake_timeout_secs = wake_timeout_secs;
    config.svg.enabled = false;
    Env {
        opts: RunOptions {
            src: src.to_str().unwrap().to_owned(),
            dst: tmp.path().join("dst"),
            ..RunOptions::default()
        },
        config,
        _tmp: tmp,
    }
}

/// Kör pipelinen som `convert [--sleep-after]` i en egen körtid.
async fn run(env: &Env, sleep_after: bool) -> pipeline::Summary {
    let (opts, config) = (env.opts.clone(), env.config.clone());
    tokio::task::spawn_blocking(move || {
        let (services, gates) = services_and_gates(&config).unwrap();
        assert_eq!(gates.len(), 1);
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let s = pipeline::run(&opts, &config, &services).await.unwrap();
            if sleep_after {
                gate::sleep_all(&gates).await;
            }
            s
        })
    })
    .await
    .unwrap()
}

fn events(e: &Events) -> Vec<String> {
    e.lock().unwrap().clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn wp11_vlm_route_wakes_granite_and_sleep_after_puts_it_to_sleep() {
    let docling = docling_mock().await;
    let (granite, ev) = start_granite(20).await;
    let env = env(&docling.uri(), granite, 5);
    let s = run(&env, true).await;
    assert_eq!(s.by_status.get("ok"), Some(&1), "{s:?}");
    let md = fs::read_to_string(env.opts.dst.join("avtal/skannat-avtal.pdf.md")).unwrap();
    assert!(md.contains("route: \"vlm\""), "{md}");
    // En väckning (sidorna delar den), och sömn först efter körningen.
    assert_eq!(
        events(&ev),
        vec!["wake_up".to_owned(), "sleep level=1 mode=wait".to_owned()]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn wp11_granite_that_does_not_wake_gives_needs_retry() {
    let docling = docling_mock().await;
    let (granite, _ev) = start_granite(3000).await;
    let env = env(&docling.uri(), granite, 1);
    let s = run(&env, false).await;
    assert_eq!(s.by_status.get("partial"), Some(&1), "{s:?}");
    let md = fs::read_to_string(env.opts.dst.join("avtal/skannat-avtal.pdf.md")).unwrap();
    assert!(md.contains("route: \"native\""), "{md}");
    let index = fs::read_to_string(env.opts.dst.join("_index.jsonl")).unwrap();
    assert!(index.contains("\"needs_retry\":true"), "{index}");
    // Inget VLM-anrop till Docling när granite-vlm inte vaknade.
    let vlm_calls = docling
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| String::from_utf8_lossy(&r.body).contains("name=\"pipeline\""))
        .count();
    assert_eq!(vlm_calls, 0);
    // Nästa körning försöker igen.
    assert_eq!(run(&env, false).await.converted, 1);
}
