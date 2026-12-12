//! ModelGate mot `mock-openai` på en lokal port (WP11.2).

#![allow(clippy::unwrap_used)]

use std::net::SocketAddr;

use mock_openai::{Events, MockConfig, Mode, Recorded};

use super::*;

fn http_config() -> HttpConfig {
    HttpConfig {
        connect_timeout_secs: 1,
        max_retries: 0,
        backoff_initial_ms: 10,
        backoff_max_ms: 20,
        extra_ca_file: None,
    }
}

async fn start(asleep: bool, wake_delay_ms: u64) -> (SocketAddr, Events) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut cfg = MockConfig::new(Mode::Svg);
    cfg.start_asleep = asleep;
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

fn gate(addr: SocketAddr, idle_secs: u64, wake_timeout_secs: u64) -> Arc<ModelGate> {
    let cfg = GateConfig {
        backend: GateBackend::VllmSleep,
        idle_secs,
        wake_timeout_secs,
    };
    ModelGate::new(
        "svg-worker",
        &format!("http://{addr}/v1"),
        &cfg,
        &http_config(),
        None,
    )
    .unwrap()
}

fn events_of(e: &Events) -> Vec<String> {
    e.lock().unwrap().clone()
}

fn sleeps(e: &Events) -> usize {
    events_of(e)
        .iter()
        .filter(|s| s.starts_with("sleep"))
        .count()
}

#[test]
fn wp11_root_url_strips_v1() {
    assert_eq!(
        root_url("http://granite-vlm:8000/v1"),
        "http://granite-vlm:8000"
    );
    assert_eq!(
        root_url("http://svg-worker:8000/v1/"),
        "http://svg-worker:8000"
    );
    assert_eq!(root_url("https://x.example/"), "https://x.example");
}

#[test]
fn wp11_gate_only_when_backend_is_set() {
    let mut c = Config::default();
    assert!(ModelGate::vlm(&c).unwrap().is_none());
    assert!(ModelGate::svg(&c).unwrap().is_none());
    c.vlm.gate.backend = GateBackend::VllmSleep;
    c.svg.gate.backend = GateBackend::VllmSleep;
    assert_eq!(
        ModelGate::vlm(&c).unwrap().unwrap().service(),
        "granite-vlm"
    );
    c.svg.enabled = false;
    assert!(ModelGate::svg(&c).unwrap().is_none());
}

#[tokio::test]
async fn wp11_wakes_sleeping_service_before_work() {
    let (addr, events) = start(true, 50).await;
    let g = gate(addr, 0, 5);
    let guard = g.ensure_ready().await.unwrap();
    assert_eq!(events_of(&events), vec!["wake_up".to_owned()]);
    assert_eq!(g.in_flight(), 1);
    drop(guard);
    assert_eq!(g.in_flight(), 0);
    // Redan vaken: ingen ny väckning.
    drop(g.ensure_ready().await.unwrap());
    assert_eq!(events_of(&events), vec!["wake_up".to_owned()]);
}

#[tokio::test]
async fn wp11_sleeps_after_idle_but_never_while_a_call_is_running() {
    let (addr, events) = start(false, 0).await;
    let g = gate(addr, 1, 5);
    let guard = g.ensure_ready().await.unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(
        sleeps(&events),
        0,
        "a running call must keep the service awake"
    );
    drop(guard);
    tokio::time::sleep(Duration::from_millis(1600)).await;
    assert_eq!(
        events_of(&events),
        vec!["sleep level=1 mode=wait".to_owned()]
    );
}

#[tokio::test]
async fn wp11_new_work_during_idle_restarts_the_timer() {
    let (addr, events) = start(false, 0).await;
    let g = gate(addr, 1, 5);
    drop(g.ensure_ready().await.unwrap());
    tokio::time::sleep(Duration::from_millis(600)).await;
    drop(g.ensure_ready().await.unwrap());
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(sleeps(&events), 0, "the first timer must be cancelled");
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert_eq!(sleeps(&events), 1);
}

#[tokio::test]
async fn wp11_wake_timeout_is_an_error() {
    let (addr, _events) = start(true, 3000).await;
    let g = gate(addr, 0, 1);
    let err = g.ensure_ready().await.unwrap_err();
    assert!(
        matches!(err, GateError::Http(_) | GateError::WakeTimeout { .. }),
        "{err}"
    );
    assert_eq!(g.in_flight(), 0, "a failed wake must not leak a guard");
}

#[tokio::test]
async fn wp11_sleep_now_for_sleep_after() {
    let (addr, events) = start(false, 0).await;
    let g = gate(addr, 0, 5);
    let guard = g.ensure_ready().await.unwrap();
    assert!(!g.sleep_now().await.unwrap(), "not while a call is running");
    drop(guard);
    assert!(g.sleep_now().await.unwrap());
    assert!(!g.sleep_now().await.unwrap(), "already asleep");
    assert_eq!(sleeps(&events), 1);
}

#[tokio::test]
async fn wp11_unreachable_service_is_an_error() {
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let g = gate(SocketAddr::from(([127, 0, 0, 1], port)), 0, 1);
    assert!(matches!(
        g.ensure_ready().await.unwrap_err(),
        GateError::Http(_)
    ));
    assert_eq!(g.in_flight(), 0);
}
