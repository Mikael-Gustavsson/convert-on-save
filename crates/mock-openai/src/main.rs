//! `mock-openai`: OpenAI-kompatibel mockserver (se biblioteket).
//!
//! ```text
//! mock-openai              kör servern på 0.0.0.0:$MOCK_PORT (standard 8000)
//! mock-openai healthcheck  GET /healthz på 127.0.0.1:$MOCK_PORT; kod 0 om 200
//! ```
//!
//! Avbilden är `FROM scratch` (ingen curl), därför är hälsokontrollen ett underkommando.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::ExitCode;
use std::time::Duration;

use mock_openai::{MockConfig, serve};

fn port() -> Result<u16, String> {
    match std::env::var("MOCK_PORT") {
        Ok(p) if !p.is_empty() => p
            .parse()
            .map_err(|e| format!("MOCK_PORT must be a port number: {e}")),
        _ => Ok(8000),
    }
}

fn healthcheck(port: u16) -> Result<(), String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let timeout = Duration::from_secs(3);
    let mut s = TcpStream::connect_timeout(&addr, timeout).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    s.write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .map_err(|e| e.to_string())?;
    let mut buf = String::new();
    s.read_to_string(&mut buf).map_err(|e| e.to_string())?;
    if buf.starts_with("HTTP/1.1 200") {
        Ok(())
    } else {
        Err(format!(
            "unexpected answer: {}",
            buf.lines().next().unwrap_or("")
        ))
    }
}

fn run(port: u16) -> Result<(), String> {
    let config = MockConfig::from_env(
        |k| std::env::var(k).ok(),
        |p: &str| std::fs::read_to_string(p),
    )?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_io()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(async move {
        let listener = tokio::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port)))
            .await
            .map_err(|e| format!("cannot listen on port {port}: {e}"))?;
        println!(
            "{}",
            serde_json::json!({
                "event": "listening",
                "port": port,
                "mode": format!("{:?}", config.mode).to_lowercase(),
                "served_model": config.served_model,
                "svg": format!("{:?}", config.svg),
            })
        );
        serve(listener, config).await.map_err(|e| e.to_string())
    })
}

fn main() -> ExitCode {
    let arg = std::env::args().nth(1);
    let port = match port() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    let result = match arg.as_deref() {
        None | Some("serve") => run(port),
        Some("healthcheck") => healthcheck(port).map(|()| println!("ok")),
        Some("-h" | "--help") => {
            println!(
                "usage: mock-openai [serve|healthcheck]\n\
                 env: MOCK_MODE=granite|svg, MOCK_SERVED_MODEL, MOCK_PORT (8000),\n\
                 MOCK_SVG=ok|broken|huge|first-broken-then-ok, MOCK_HUGE_BYTES, MOCK_DOCLANG_FILE,\n\
                 MOCK_WAKE_DELAY_MS, MOCK_START_ASLEEP=true|false"
            );
            Ok(())
        }
        Some(other) => Err(format!("unknown command {other:?}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
