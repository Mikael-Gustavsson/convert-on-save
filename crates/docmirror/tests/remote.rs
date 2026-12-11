//! Fjärrmotorer (WP10): `https://` med egen CA och API-nyckel mot en lokal TLS-mock.
//!
//! Servern får ett självsignerat certifikat (rcgen, skapat i testet) för `127.0.0.1`.
//! Klienten ska lita på det bara via `http.extra_ca_file` (Mozillas inbyggda rötter
//! räcker inte för en egen CA), och skicka `Authorization: Bearer` till både
//! `GET /models` och `POST /chat/completions`.

#![allow(clippy::unwrap_used)]

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use docmirror::clients::docling::VlmCheck;
use docmirror::clients::svg::SvgClient;
use docmirror::config::{Config, Secret};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Mottagna anrop: första raden och huvuden (gemener).
type Seen = Arc<Mutex<Vec<String>>>;

struct TlsMock {
    addr: SocketAddr,
    ca_pem: String,
    seen: Seen,
}

#[allow(deprecated)]
fn ring() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// En OpenAI-lik TLS-server som serverar `model` och svarar med en SVG.
async fn start_tls_mock(model: &'static str) -> TlsMock {
    let key =
        rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_owned(), "localhost".to_owned()])
            .unwrap();
    let ca_pem = key.cert.pem();
    let cert: CertificateDer<'static> = key.cert.der().clone();
    let private = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.signing_key.serialize_der()));
    let server = rustls::ServerConfig::builder_with_provider(ring())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert], private)
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen: Seen = Arc::default();
    let log = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                return;
            };
            let acceptor = acceptor.clone();
            let log = log.clone();
            tokio::spawn(async move {
                // TLS-fel (klienten litar inte på certifikatet) avslutar bara anslutningen.
                let Ok(mut tls) = acceptor.accept(tcp).await else {
                    return;
                };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 8192];
                let head_end = loop {
                    let n = tls.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break i + 4;
                    }
                };
                let head = String::from_utf8_lossy(&buf[..head_end]).to_lowercase();
                let length: usize = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(0);
                while buf.len() < head_end + length {
                    let n = tls.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                log.lock().unwrap().push(head.clone());
                let body = if head.starts_with("get /v1/models") {
                    serde_json::json!({"object": "list", "data": [{"id": model, "object": "model"}]})
                } else {
                    serde_json::json!({
                        "object": "chat.completion",
                        "choices": [{"index": 0, "finish_reason": "stop", "message": {
                            "role": "assistant",
                            "content": "<svg xmlns=\"http://www.w3.org/2000/svg\"><text>FJÄRR</text></svg>"
                        }}]
                    })
                }
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = tls.write_all(resp.as_bytes()).await;
                let _ = tls.shutdown().await;
            });
        }
    });
    TlsMock { addr, ca_pem, seen }
}

fn config(tmp: &tempfile::TempDir, mock: &TlsMock, with_ca: bool) -> Config {
    let mut c = Config::default();
    c.http.connect_timeout_secs = 2;
    c.http.max_retries = 0;
    if with_ca {
        let ca = tmp.path().join("ca.pem");
        std::fs::write(&ca, &mock.ca_pem).unwrap();
        c.http.extra_ca_file = Some(ca);
    }
    let base = format!("https://127.0.0.1:{}/v1", mock.addr.port());
    c.vlm.url = base.clone();
    c.vlm.api_key = Secret::new("vlm-nyckel");
    c.svg.url = base;
    c.svg.api_key = Secret::new("svg-nyckel");
    c.validate().unwrap();
    c
}

#[tokio::test]
async fn wp10_https_with_extra_ca_and_bearer_to_svg_service() {
    let mock = start_tls_mock("Unlimited-SVG").await;
    let tmp = tempfile::tempdir().unwrap();
    let client = SvgClient::from_config(&config(&tmp, &mock, true)).unwrap();
    client.check_model().await.unwrap();
    let svg = client
        .complete("data:image/png;base64,AAAA", 0.0, 100)
        .await
        .unwrap();
    assert!(svg.contains("FJÄRR"), "{svg}");
    let seen = mock.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert!(seen[0].starts_with("get /v1/models"), "{seen:?}");
    assert!(seen[1].starts_with("post /v1/chat/completions"), "{seen:?}");
    for head in &seen {
        assert!(head.contains("authorization: bearer svg-nyckel"), "{head}");
    }
}

#[tokio::test]
async fn wp10_https_vlm_model_check_sends_bearer() {
    let mock = start_tls_mock("ibm-granite/granite-docling-v2-500m").await;
    let tmp = tempfile::tempdir().unwrap();
    VlmCheck::from_config(&config(&tmp, &mock, true))
        .unwrap()
        .run()
        .await
        .unwrap();
    let seen = mock.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert!(
        seen[0].contains("authorization: bearer vlm-nyckel"),
        "{seen:?}"
    );
}

#[tokio::test]
async fn wp10_https_without_the_ca_is_rejected() {
    let mock = start_tls_mock("Unlimited-SVG").await;
    let tmp = tempfile::tempdir().unwrap();
    let client = SvgClient::from_config(&config(&tmp, &mock, false)).unwrap();
    let err = client.check_model().await.unwrap_err().to_string();
    assert!(
        err.to_lowercase().contains("certificate") || err.contains("unreachable"),
        "{err}"
    );
    assert!(
        !err.contains("svg-nyckel"),
        "the key must never appear in errors: {err}"
    );
    assert!(mock.seen.lock().unwrap().is_empty());
}
