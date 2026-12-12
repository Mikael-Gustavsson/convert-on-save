//! Mockservern över riktig TCP (anslutning per anrop, som reqwest/docling-rs).

#![allow(clippy::unwrap_used)]

use std::net::SocketAddr;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

async fn start(config: MockConfig) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(serve(listener, config));
    addr
}

/// Skickar ett råt anrop och returnerar (status, huvud, kropp).
async fn raw(addr: SocketAddr, request: &[u8]) -> (u16, String, String) {
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(request).await.unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).await.unwrap();
    let text = String::from_utf8(out).unwrap();
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let status = head[9..12].parse().unwrap();
    (status, head.to_owned(), body.to_owned())
}

async fn post(addr: SocketAddr, body: &Value) -> (u16, String, String) {
    let b = body.to_string();
    let req = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{b}",
        b.len()
    );
    raw(addr, req.as_bytes()).await
}

fn chat_body(model: &str, image: &str, stream: bool) -> Value {
    json!({
        "model": model,
        "messages": [{"role": "user", "content": [
            {"type": "image_url", "image_url": {"url": image}},
            {"type": "text", "text": "<image> SVG:"}
        ]}],
        "temperature": 0,
        "max_tokens": 100,
        "stream": stream,
    })
}

fn content(body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap();
    v["choices"][0]["message"]["content"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// Sätter ihop innehållet ur ett SSE-svar och kontrollerar avslutningen.
fn sse_content(body: &str) -> String {
    let mut out = String::new();
    let mut done = false;
    for line in body.lines().filter(|l| !l.is_empty()) {
        let data = line.strip_prefix("data: ").unwrap();
        if data == "[DONE]" {
            done = true;
            continue;
        }
        let v: Value = serde_json::from_str(data).unwrap();
        out.push_str(v["choices"][0]["delta"]["content"].as_str().unwrap_or(""));
    }
    assert!(done, "no [DONE]");
    out
}

#[tokio::test]
async fn models_health_and_unknown_route() {
    let addr = start(MockConfig::new(Mode::Granite)).await;
    let (st, _, body) = raw(addr, b"GET /v1/models HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert_eq!(st, 200);
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["data"][0]["id"], "ibm-granite/granite-docling-v2-500m");
    assert_eq!(raw(addr, b"GET /health HTTP/1.1\r\n\r\n").await.0, 200);
    assert_eq!(raw(addr, b"GET /healthz HTTP/1.1\r\n\r\n").await.0, 200);
    assert_eq!(raw(addr, b"GET /nope HTTP/1.1\r\n\r\n").await.0, 404);
}

#[tokio::test]
async fn granite_returns_doclang_with_marker_and_rejects_other_models() {
    let addr = start(MockConfig::new(Mode::Granite)).await;
    let model = "ibm-granite/granite-docling-v2-500m";
    let (st, _, body) = post(addr, &chat_body(model, "data:image/png;base64,AAAA", false)).await;
    assert_eq!(st, 200);
    let c = content(&body);
    assert!(c.starts_with("<doclang>") && c.ends_with("</doclang>"));
    assert!(c.contains(VLM_MARKER) && c.contains("Göteborgs"));
    // WP10: samma format som riktig Granite Docling V2 (inga <loc_N>).
    assert!(
        c.contains("<location value=\"50\"/>") && !c.contains("<loc_"),
        "{c}"
    );

    let (st, _, body) = post(
        addr,
        &chat_body("ibm-granite/granite-docling-v2-2b", "", false),
    )
    .await;
    assert_eq!(st, 404);
    assert!(body.contains("does not exist"));
}

#[tokio::test]
async fn chunked_request_and_streaming_response() {
    let addr = start(MockConfig::new(Mode::Granite)).await;
    let b = chat_body("ibm-granite/granite-docling-v2-500m", "", true).to_string();
    let (first, rest) = b.split_at(10);
    let req = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{first}\r\n{:x}\r\n{rest}\r\n0\r\n\r\n",
        first.len(),
        rest.len()
    );
    let (st, head, body) = raw(addr, req.as_bytes()).await;
    assert_eq!(st, 200);
    assert!(head.contains("text/event-stream"));
    assert_eq!(sse_content(&body), DEFAULT_DOCLANG);
}

#[tokio::test]
async fn svg_behaviours() {
    let mut cfg = MockConfig::new(Mode::Svg);
    let addr = start(cfg.clone()).await;
    let (_, _, body) = post(addr, &chat_body("Unlimited-SVG", "img-a", false)).await;
    assert_eq!(content(&body), OK_SVG);

    cfg.svg = SvgBehavior::Broken;
    let addr = start(cfg.clone()).await;
    let (_, _, body) = post(addr, &chat_body("Unlimited-SVG", "img-a", true)).await;
    assert_eq!(sse_content(&body), BROKEN_SVG);

    cfg.svg = SvgBehavior::Huge;
    cfg.huge_bytes = 10_000;
    let addr = start(cfg.clone()).await;
    let (_, _, body) = post(addr, &chat_body("Unlimited-SVG", "img-a", false)).await;
    let svg = content(&body);
    assert!(svg.len() >= 10_000 && svg.ends_with("</svg>"));

    cfg.svg = SvgBehavior::FirstBrokenThenOk;
    let addr = start(cfg).await;
    for (image, expected) in [
        ("img-a", BROKEN_SVG),
        ("img-a", OK_SVG),
        ("img-b", BROKEN_SVG),
        ("img-a", OK_SVG),
        ("img-b", OK_SVG),
    ] {
        let (_, _, body) = post(addr, &chat_body("Unlimited-SVG", image, false)).await;
        assert_eq!(content(&body), expected, "{image}");
    }
}

#[test]
fn config_from_env() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |k: &str| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| (*v).to_owned())
        }
    };
    let none = |_: &str| -> io::Result<String> { Err(io::ErrorKind::NotFound.into()) };
    let c = MockConfig::from_env(env(&[]), none).unwrap();
    assert_eq!(c, MockConfig::new(Mode::Granite));
    let c = MockConfig::from_env(
        env(&[
            ("MOCK_MODE", "svg"),
            ("MOCK_SVG", "first-broken-then-ok"),
            ("MOCK_SERVED_MODEL", "x"),
            ("MOCK_HUGE_BYTES", "5"),
        ]),
        none,
    )
    .unwrap();
    assert_eq!(c.mode, Mode::Svg);
    assert_eq!(c.svg, SvgBehavior::FirstBrokenThenOk);
    assert_eq!((c.served_model.as_str(), c.huge_bytes), ("x", 5));
    let c = MockConfig::from_env(env(&[("MOCK_DOCLANG_FILE", "/f")]), |_| {
        Ok("<doclang>x</doclang>".to_owned())
    })
    .unwrap();
    assert_eq!(c.doclang, "<doclang>x</doclang>");
    assert!(MockConfig::from_env(env(&[("MOCK_MODE", "x")]), none).is_err());
    assert!(MockConfig::from_env(env(&[("MOCK_SVG", "x")]), none).is_err());
    assert!(MockConfig::from_env(env(&[("MOCK_DOCLANG_FILE", "/f")]), none).is_err());
}

#[test]
fn prompt_extraction() {
    let (p, imgs) = prompt_and_images(&json!({"messages": [
        {"role": "system", "content": "sys"},
        {"role": "user", "content": [{"type": "text", "text": "<doclang>"},
                                      {"type": "image_url", "image_url": {"url": "data:x"}}]}
    ]}));
    assert_eq!(p, "sys <doclang>");
    assert_eq!(imgs, vec!["data:x".to_owned()]);
}

async fn control(addr: SocketAddr, method: &str, target: &str) -> (u16, String) {
    let req = format!("{method} {target} HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\n\r\n");
    let (status, _, body) = raw(addr, req.as_bytes()).await;
    (status, body)
}

#[tokio::test]
async fn wp11_sleep_wake_and_chat_while_asleep() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut cfg = MockConfig::new(Mode::Svg);
    cfg.wake_delay_ms = 20;
    let events = Events::default();
    tokio::spawn(serve_with_events(
        listener,
        cfg,
        Recorded::default(),
        events.clone(),
    ));

    assert_eq!(
        control(addr, "GET", "/is_sleeping").await,
        (200, r#"{"is_sleeping":false}"#.to_owned())
    );
    assert_eq!(
        control(addr, "POST", "/sleep?level=1&mode=wait").await.0,
        200
    );
    assert_eq!(
        control(addr, "GET", "/is_sleeping").await.1,
        r#"{"is_sleeping":true}"#
    );
    // Under sömn: 503 för chat, men modellistan och hälsan svarar.
    let (status, _, _) = post(addr, &chat_body("Unlimited-SVG", "data:x", false)).await;
    assert_eq!(status, 503);
    assert_eq!(control(addr, "GET", "/v1/models").await.0, 200);
    assert_eq!(control(addr, "GET", "/health").await.0, 200);

    assert_eq!(control(addr, "POST", "/wake_up").await.0, 200);
    let (status, _, _) = post(addr, &chat_body("Unlimited-SVG", "data:x", false)).await;
    assert_eq!(status, 200);
    assert_eq!(
        *events.lock().unwrap(),
        vec![
            "sleep level=1 mode=wait".to_owned(),
            "chat_while_asleep".to_owned(),
            "wake_up".to_owned(),
            "chat".to_owned(),
        ]
    );
}

#[test]
fn wp11_sleep_settings_from_env() {
    let env = |k: &str| match k {
        "MOCK_WAKE_DELAY_MS" => Some("250".to_owned()),
        "MOCK_START_ASLEEP" => Some("true".to_owned()),
        _ => None,
    };
    let c = MockConfig::from_env(env, |_| Ok(String::new())).unwrap();
    assert_eq!(c.wake_delay_ms, 250);
    assert!(c.start_asleep);
    let bad = |k: &str| (k == "MOCK_START_ASLEEP").then(|| "maybe".to_owned());
    assert!(MockConfig::from_env(bad, |_| Ok(String::new())).is_err());
}
