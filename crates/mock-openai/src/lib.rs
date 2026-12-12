//! OpenAI-kompatibel mockserver för `granite-vlm` och `svg-worker` (WP6).
//!
//! Används i profilen `mock` i `compose.yaml` och in-process i testerna. Servern svarar
//! som vLLM:s OpenAI-API, men med fasta svar:
//!
//! | Väg | Svar |
//! |---|---|
//! | `GET /v1/models` | `{"object":"list","data":[{"id":<served_model>,…}]}` |
//! | `POST /v1/chat/completions` | Assistentsvar, utan eller med `stream: true` (SSE, `data: …` + `data: [DONE]`) |
//! | `GET /health` | 200 utan innehåll (som vLLM) |
//! | `GET /healthz` | `{"status":"ok"}` |
//! | `POST /sleep?level=N&mode=M` | 200; servern sover (som vLLM med `--enable-sleep-mode` och `VLLM_SERVER_DEV_MODE=1`) |
//! | `POST /wake_up` | 200 efter `wake_delay_ms`; servern är vaken |
//! | `GET /is_sleeping` | `{"is_sleeping":true\|false}` |
//!
//! **Lägen** ([`Mode`]): `granite` svarar med ett DocLang-dokument i samma format som
//! riktig Granite Docling V2 500M (`<heading>`, `<text>`, fyra `<location value="N"/>`
//! per element och inga `<loc_N>`; `docs/steg0-cpu-runners.md` 2.2, WP10). docling-rs
//! 2.100.1 ger då, som med den riktiga modellen, tom `prov`. Svaret har markören
//! `VLM-MOCK`, så att det syns att VLM-vägen användes; `svg` svarar med en
//! `<svg>…</svg>` enligt [`SvgBehavior`]. Ett anrop med ett annat `model` än det
//! serverade ger 404 som i vLLM.
//!
//! **Sömn (WP11.2):** under sömn svarar `POST /v1/chat/completions` 503, så att ett test
//! märker ett anrop som `docmirror` inte väckt tjänsten för (riktig vLLM köar anropet
//! tills den väcks, vilket i praktiken ger en tidsgräns). `/v1/models` och `/health`
//! svarar som vanligt. Sömn- och väckningsanropen sparas med [`serve_with_events`].
//!
//! **Loggning:** varje anrop till `/v1/*` (utom hälsokontroller) skrivs som en
//! JSON-rad till stdout med `model`, `prompt`, `temperature`, `top_p`, `top_k`,
//! `repetition_penalty`, `max_tokens`, `stream`, antal bilder, bild-URL:ens prefix
//! m.m., så att tester kan kontrollera vad Docling/docmirror skickade. In-process kan
//! hela anropen dessutom samlas in med [`serve_recorded`].
//!
//! **HTTP:** handskrivet HTTP/1.1 på tokio (Content-Length eller chunked i
//! anropet, `Connection: close` i svaret). Det räcker för reqwest och docling-rs och
//! undviker hyper/axum i en testmock.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

/// Största tillåtna huvud (byte).
const MAX_HEADER_BYTES: usize = 64 * 1024;
/// Största tillåtna kropp (byte); en sida som PNG-data-URI är några hundra kB.
const MAX_BODY_BYTES: usize = 256 * 1024 * 1024;
/// Storleken på innehållsbitarna i ett SSE-svar (tecken).
const STREAM_CHUNK_CHARS: usize = 256;

/// Markören som granite-läget skriver i varje svar.
pub const VLM_MARKER: &str = "VLM-MOCK";

/// Standardsvar i granite-läget: DocLang med rubrik och stycke (svenska tecken), i den
/// riktiga modellens format (`<location value="N"/>`).
pub const DEFAULT_DOCLANG: &str = "<doclang><heading><location value=\"50\"/><location value=\"40\"/><location value=\"450\"/><location value=\"60\"/>VLM-MOCK: sidan tolkad av Granite-mocken</heading><text><location value=\"50\"/><location value=\"80\"/><location value=\"450\"/><location value=\"120\"/>VLM-MOCK Göteborgs hamn är Nordens största hamn, och avtalet gäller från den 1 januari 2025.</text></doclang>";

/// Giltig SVG i svg-läget.
pub const OK_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100" width="200" height="100"><rect x="10" y="10" width="80" height="40" fill="none" stroke="#000"/><line x1="90" y1="30" x2="120" y2="30" stroke="#000"/><rect x="120" y="10" width="70" height="40" fill="none" stroke="#000"/><text x="15" y="35" font-size="10">VLM-MOCK-SVG</text></svg>"##;

/// Trasig SVG (oavslutade element): ska underkännas av XML-valideringen.
pub const BROKEN_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><g><rect x="10" y="10" width="80" height="80"></svg>"#;

/// Läge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Granite Docling V2: DocLang-svar.
    Granite,
    /// Unlimited-SVG: SVG-svar.
    Svg,
}

/// Vad svg-läget svarar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SvgBehavior {
    /// Alltid giltig SVG ([`OK_SVG`]).
    Ok,
    /// Alltid trasig SVG ([`BROKEN_SVG`]).
    Broken,
    /// Giltig men för stor SVG (`huge_bytes`).
    Huge,
    /// Trasig första gången en bild skickas, giltig vid omförsök med samma bild.
    FirstBrokenThenOk,
}

/// Inställningar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockConfig {
    /// Läge.
    pub mode: Mode,
    /// Modellnamnet i `/v1/models` (vLLM:s `--served-model-name`).
    pub served_model: String,
    /// Svar i svg-läget.
    pub svg: SvgBehavior,
    /// DocLang-svar i granite-läget.
    pub doclang: String,
    /// Minsta storlek (byte) på SVG:n i läget `huge`.
    pub huge_bytes: usize,
    /// Hur länge `POST /wake_up` tar (millisekunder).
    pub wake_delay_ms: u64,
    /// Servern sover från start.
    pub start_asleep: bool,
}

impl MockConfig {
    /// Standardinställningar för ett läge.
    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            served_model: match mode {
                Mode::Granite => "ibm-granite/granite-docling-v2-500m".to_owned(),
                Mode::Svg => "Unlimited-SVG".to_owned(),
            },
            svg: SvgBehavior::Ok,
            doclang: DEFAULT_DOCLANG.to_owned(),
            huge_bytes: 2 * 1024 * 1024,
            wake_delay_ms: 0,
            start_asleep: false,
        }
    }

    /// Inställningar från miljövariabler (`get` slår upp en variabel):
    /// `MOCK_MODE=granite|svg` (standard `granite`), `MOCK_SERVED_MODEL`,
    /// `MOCK_SVG=ok|broken|huge|first-broken-then-ok`, `MOCK_HUGE_BYTES`,
    /// `MOCK_DOCLANG_FILE` (fil med DocLang-svaret; läses av anroparen via `read`),
    /// `MOCK_WAKE_DELAY_MS` (väckningstid, standard 0) och `MOCK_START_ASLEEP=true`.
    pub fn from_env(
        get: impl Fn(&str) -> Option<String>,
        read: impl Fn(&str) -> io::Result<String>,
    ) -> Result<Self, String> {
        let mode = match get("MOCK_MODE").as_deref().unwrap_or("granite") {
            "granite" => Mode::Granite,
            "svg" => Mode::Svg,
            other => return Err(format!("MOCK_MODE must be granite or svg, got {other:?}")),
        };
        let mut c = Self::new(mode);
        if let Some(m) = get("MOCK_SERVED_MODEL").filter(|m| !m.is_empty()) {
            c.served_model = m;
        }
        c.svg = match get("MOCK_SVG").as_deref().unwrap_or("ok") {
            "ok" => SvgBehavior::Ok,
            "broken" => SvgBehavior::Broken,
            "huge" => SvgBehavior::Huge,
            "first-broken-then-ok" => SvgBehavior::FirstBrokenThenOk,
            other => {
                return Err(format!(
                    "MOCK_SVG must be ok, broken, huge or first-broken-then-ok, got {other:?}"
                ));
            }
        };
        if let Some(n) = get("MOCK_HUGE_BYTES").filter(|n| !n.is_empty()) {
            c.huge_bytes = n
                .parse()
                .map_err(|e| format!("MOCK_HUGE_BYTES must be a number: {e}"))?;
        }
        if let Some(path) = get("MOCK_DOCLANG_FILE").filter(|p| !p.is_empty()) {
            c.doclang = read(&path).map_err(|e| format!("cannot read {path}: {e}"))?;
        }
        if let Some(n) = get("MOCK_WAKE_DELAY_MS").filter(|n| !n.is_empty()) {
            c.wake_delay_ms = n
                .parse()
                .map_err(|e| format!("MOCK_WAKE_DELAY_MS must be a number: {e}"))?;
        }
        c.start_asleep = match get("MOCK_START_ASLEEP").as_deref().unwrap_or("false") {
            "true" | "1" => true,
            "false" | "0" | "" => false,
            other => {
                return Err(format!(
                    "MOCK_START_ASLEEP must be true or false, got {other:?}"
                ));
            }
        };
        Ok(c)
    }
}

/// Kroppen (JSON) för varje `POST /v1/chat/completions`, i ankomstordning.
pub type Recorded = Arc<Mutex<Vec<Value>>>;

/// Händelser i ankomstordning: `sleep level=N mode=M`, `wake_up`, `chat`, och
/// `chat_while_asleep` för ett chat-anrop under sömn.
pub type Events = Arc<Mutex<Vec<String>>>;

/// Tillstånd som delas mellan anslutningarna.
#[derive(Debug)]
struct State {
    config: MockConfig,
    seen_images: Mutex<HashSet<u64>>,
    counter: AtomicU64,
    recorded: Recorded,
    sleeping: AtomicBool,
    events: Events,
}

impl State {
    fn event(&self, e: impl Into<String>) {
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(e.into());
    }
}

/// Kör servern på `listener` tills processen avslutas.
pub async fn serve(listener: TcpListener, config: MockConfig) -> io::Result<()> {
    serve_recorded(listener, config, Recorded::default()).await
}

/// Som [`serve`], men varje chat-anrops kropp sparas i `recorded` (för tester).
pub async fn serve_recorded(
    listener: TcpListener,
    config: MockConfig,
    recorded: Recorded,
) -> io::Result<()> {
    serve_with_events(listener, config, recorded, Events::default()).await
}

/// Som [`serve_recorded`], men sömn, väckning och chat-anrop sparas dessutom i `events`.
pub async fn serve_with_events(
    listener: TcpListener,
    config: MockConfig,
    recorded: Recorded,
    events: Events,
) -> io::Result<()> {
    let state = Arc::new(State {
        sleeping: AtomicBool::new(config.start_asleep),
        config,
        seen_images: Mutex::new(HashSet::new()),
        counter: AtomicU64::new(0),
        recorded,
        events,
    });
    loop {
        let (stream, _) = listener.accept().await?;
        let st = state.clone();
        tokio::spawn(async move {
            if let Err(e) = handle(stream, &st).await {
                log(&json!({"event": "connection_error", "error": e.to_string()}));
            }
        });
    }
}

fn log(v: &Value) {
    println!("{v}");
}

/// Ett HTTP-anrop.
#[derive(Debug)]
struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

fn invalid(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

async fn read_line_limited<R: AsyncBufRead + Unpin>(
    r: &mut R,
    line: &mut String,
    total: &mut usize,
) -> io::Result<()> {
    line.clear();
    let n = r.read_line(line).await?;
    if n == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    *total += n;
    if *total > MAX_HEADER_BYTES {
        return Err(invalid("header too large"));
    }
    Ok(())
}

/// Läser huvudet (anropsrad + rubriker).
async fn read_head<R: AsyncBufRead + Unpin>(r: &mut R) -> io::Result<Option<Request>> {
    let mut line = String::new();
    if r.read_line(&mut line).await? == 0 {
        return Ok(None);
    }
    let mut total = line.len();
    let mut parts = line.split_whitespace();
    let method = parts.next().ok_or_else(|| invalid("empty request line"))?;
    let path = parts.next().ok_or_else(|| invalid("no request target"))?;
    let mut req = Request {
        method: method.to_owned(),
        path: path.to_owned(),
        headers: Vec::new(),
        body: Vec::new(),
    };
    loop {
        read_line_limited(r, &mut line, &mut total).await?;
        let l = line.trim_end();
        if l.is_empty() {
            break;
        }
        if let Some((k, v)) = l.split_once(':') {
            req.headers
                .push((k.trim().to_ascii_lowercase(), v.trim().to_owned()));
        }
    }
    Ok(Some(req))
}

/// Läser kroppen enligt `Content-Length` eller `Transfer-Encoding: chunked`.
async fn read_body<R: AsyncBufRead + Unpin>(r: &mut R, req: &Request) -> io::Result<Vec<u8>> {
    let chunked = req
        .header("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    if !chunked {
        let len = match req.header("content-length") {
            Some(v) => v
                .parse::<usize>()
                .map_err(|_| invalid("bad content-length"))?,
            None => 0,
        };
        if len > MAX_BODY_BYTES {
            return Err(invalid("body too large"));
        }
        let mut body = vec![0u8; len];
        r.read_exact(&mut body).await?;
        return Ok(body);
    }
    let mut body = Vec::new();
    let mut line = String::new();
    loop {
        // Gränsen för radlängd gäller per storleksrad.
        let mut total = 0usize;
        read_line_limited(r, &mut line, &mut total).await?;
        let size_hex = line.trim().split(';').next().unwrap_or("");
        let size = usize::from_str_radix(size_hex, 16).map_err(|_| invalid("bad chunk size"))?;
        if size == 0 {
            // Eventuella trailer-rader fram till en tom rad.
            loop {
                read_line_limited(r, &mut line, &mut total).await?;
                if line.trim_end().is_empty() {
                    return Ok(body);
                }
            }
        }
        if body.len() + size > MAX_BODY_BYTES {
            return Err(invalid("body too large"));
        }
        let start = body.len();
        body.resize(start + size, 0);
        r.read_exact(&mut body[start..]).await?;
        let mut crlf = [0u8; 2];
        r.read_exact(&mut crlf).await?;
    }
}

async fn handle(stream: TcpStream, state: &State) -> io::Result<()> {
    let (rd, mut wr) = stream.into_split();
    let mut rd = BufReader::new(rd);
    let Some(mut req) = read_head(&mut rd).await? else {
        return Ok(());
    };
    if req
        .header("expect")
        .is_some_and(|v| v.eq_ignore_ascii_case("100-continue"))
    {
        wr.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").await?;
    }
    req.body = read_body(&mut rd, &req).await?;
    let path = req.path.split('?').next().unwrap_or("").to_owned();
    match (req.method.as_str(), path.as_str()) {
        ("GET", "/health") => respond(&mut wr, 200, "text/plain", b"").await,
        ("GET", "/healthz") => respond_json(&mut wr, 200, &json!({"status": "ok"})).await,
        ("GET", "/v1/models") => {
            log(&json!({"event": "models", "path": path}));
            respond_json(&mut wr, 200, &models_body(&state.config)).await
        }
        ("POST", "/v1/chat/completions") => chat(&mut wr, state, &req.body).await,
        ("POST", "/sleep") => {
            let level = query_param(&req.path, "level").unwrap_or("1").to_owned();
            let mode = query_param(&req.path, "mode").unwrap_or("abort").to_owned();
            log(&json!({"event": "sleep", "level": level, "mode": mode}));
            state.event(format!("sleep level={level} mode={mode}"));
            state.sleeping.store(true, Ordering::SeqCst);
            respond(&mut wr, 200, "text/plain", b"").await
        }
        ("POST", "/wake_up") => {
            if state.config.wake_delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(state.config.wake_delay_ms)).await;
            }
            log(&json!({"event": "wake_up"}));
            state.event("wake_up");
            state.sleeping.store(false, Ordering::SeqCst);
            respond(&mut wr, 200, "text/plain", b"").await
        }
        ("GET", "/is_sleeping") => {
            let v = json!({"is_sleeping": state.sleeping.load(Ordering::SeqCst)});
            respond_json(&mut wr, 200, &v).await
        }
        _ => {
            log(&json!({"event": "not_found", "method": req.method, "path": path}));
            respond_json(
                &mut wr,
                404,
                &error_body(
                    &format!("no route {} {}", req.method, path),
                    "NotFoundError",
                    404,
                ),
            )
            .await
        }
    }
}

/// Värdet för `name` i anropets query-sträng (utan avkodning).
fn query_param<'a>(target: &'a str, name: &str) -> Option<&'a str> {
    let (_, query) = target.split_once('?')?;
    query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

async fn respond<W: AsyncWriteExt + Unpin>(
    w: &mut W,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        reason(status),
        body.len()
    );
    w.write_all(head.as_bytes()).await?;
    w.write_all(body).await?;
    w.flush().await?;
    w.shutdown().await
}

async fn respond_json<W: AsyncWriteExt + Unpin>(
    w: &mut W,
    status: u16,
    v: &Value,
) -> io::Result<()> {
    respond(w, status, "application/json", v.to_string().as_bytes()).await
}

fn error_body(message: &str, kind: &str, code: u16) -> Value {
    json!({"error": {"message": message, "type": kind, "param": null, "code": code}})
}

/// Svaret på `GET /v1/models` (samma form som vLLM).
pub fn models_body(config: &MockConfig) -> Value {
    json!({
        "object": "list",
        "data": [{
            "id": config.served_model,
            "object": "model",
            "created": 0,
            "owned_by": "vllm",
            "root": config.served_model,
            "parent": null,
            "max_model_len": 32768,
        }]
    })
}

/// Text (alla textdelar) och bild-URL:er ur `messages`.
pub fn prompt_and_images(body: &Value) -> (String, Vec<String>) {
    let mut texts = Vec::new();
    let mut images = Vec::new();
    for msg in body["messages"].as_array().into_iter().flatten() {
        match &msg["content"] {
            Value::String(s) => texts.push(s.clone()),
            Value::Array(parts) => {
                for p in parts {
                    match p["type"].as_str() {
                        Some("text") => texts.push(p["text"].as_str().unwrap_or("").to_owned()),
                        Some("image_url") => images.push(
                            p["image_url"]["url"]
                                .as_str()
                                .or_else(|| p["image_url"].as_str())
                                .unwrap_or("")
                                .to_owned(),
                        ),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    (texts.join(" "), images)
}

/// En SVG som är större än `min_bytes` men giltig.
pub fn huge_svg(min_bytes: usize) -> String {
    let mut s = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 1000" width="1000" height="1000">"#,
    );
    let mut i = 0usize;
    while s.len() < min_bytes {
        s.push_str(&format!(
            r##"<rect x="{}" y="{}" width="3" height="3" fill="#000"/>"##,
            i % 1000,
            (i / 1000) % 1000
        ));
        i += 1;
    }
    s.push_str("</svg>");
    s
}

fn hash_images(images: &[String], prompt: &str) -> u64 {
    let mut h = DefaultHasher::new();
    images.hash(&mut h);
    if images.is_empty() {
        prompt.hash(&mut h);
    }
    h.finish()
}

/// Assistentsvaret för ett anrop.
fn completion_text(state: &State, prompt: &str, images: &[String]) -> String {
    let c = &state.config;
    match c.mode {
        Mode::Granite => c.doclang.clone(),
        Mode::Svg => match c.svg {
            SvgBehavior::Ok => OK_SVG.to_owned(),
            SvgBehavior::Broken => BROKEN_SVG.to_owned(),
            SvgBehavior::Huge => huge_svg(c.huge_bytes),
            SvgBehavior::FirstBrokenThenOk => {
                let key = hash_images(images, prompt);
                let first = state
                    .seen_images
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(key);
                if first {
                    BROKEN_SVG.to_owned()
                } else {
                    OK_SVG.to_owned()
                }
            }
        },
    }
}

async fn chat<W: AsyncWriteExt + Unpin>(w: &mut W, state: &State, body: &[u8]) -> io::Result<()> {
    let req: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => {
            log(&json!({"event": "bad_request", "error": e.to_string()}));
            return respond_json(
                w,
                400,
                &error_body(&format!("invalid JSON: {e}"), "BadRequestError", 400),
            )
            .await;
        }
    };
    let (prompt, images) = prompt_and_images(&req);
    let model = req["model"].as_str().map(str::to_owned);
    let stream = req["stream"].as_bool().unwrap_or(false);
    log(&json!({
        "event": "chat",
        "model": model,
        "prompt": prompt,
        "temperature": req["temperature"],
        "top_p": req["top_p"],
        "top_k": req["top_k"],
        "repetition_penalty": req["repetition_penalty"],
        "max_tokens": req["max_tokens"],
        "image_url_prefix": images.first().map(|u| u.chars().take(22).collect::<String>()),
        "stream": stream,
        "images": images.len(),
        "image_bytes": images.iter().map(String::len).sum::<usize>(),
        "skip_special_tokens": req["skip_special_tokens"],
        "mm_processor_kwargs": req["mm_processor_kwargs"],
    }));
    state
        .recorded
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(req.clone());
    if state.sleeping.load(Ordering::SeqCst) {
        state.event("chat_while_asleep");
        return respond_json(
            w,
            503,
            &error_body(
                "the engine is sleeping (POST /wake_up first)",
                "ServiceUnavailableError",
                503,
            ),
        )
        .await;
    }
    state.event("chat");
    let served = &state.config.served_model;
    if let Some(m) = &model
        && m != served
    {
        return respond_json(
            w,
            404,
            &error_body(
                &format!("The model `{m}` does not exist."),
                "NotFoundError",
                404,
            ),
        )
        .await;
    }
    let n = state.counter.fetch_add(1, Ordering::Relaxed) + 1;
    let id = format!("chatcmpl-mock-{n}");
    let text = completion_text(state, &prompt, &images);
    let tokens = text.len() / 4 + 1;
    if !stream {
        let v = json!({
            "id": id,
            "object": "chat.completion",
            "created": 0,
            "model": served,
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": text},
                "finish_reason": "stop",
            }],
            "usage": {"prompt_tokens": 1, "completion_tokens": tokens, "total_tokens": tokens + 1},
        });
        return respond_json(w, 200, &v).await;
    }
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n";
    w.write_all(head.as_bytes()).await?;
    let chunk = |delta: Value, finish: Value| {
        json!({
            "id": id,
            "object": "chat.completion.chunk",
            "created": 0,
            "model": served,
            "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
        })
    };
    let mut events = vec![chunk(
        json!({"role": "assistant", "content": ""}),
        Value::Null,
    )];
    let chars: Vec<char> = text.chars().collect();
    for piece in chars.chunks(STREAM_CHUNK_CHARS) {
        let s: String = piece.iter().collect();
        events.push(chunk(json!({"content": s}), Value::Null));
    }
    events.push(chunk(json!({}), json!("stop")));
    for e in events {
        w.write_all(format!("data: {e}\n\n").as_bytes()).await?;
    }
    w.write_all(b"data: [DONE]\n\n").await?;
    w.flush().await?;
    w.shutdown().await
}

#[cfg(test)]
mod tests;
