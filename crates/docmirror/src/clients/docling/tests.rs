//! Docling-klienten och -konverteraren mot en lokal mock-server (FR-08, NFR-06).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::config::HttpConfig;
use crate::images::ImageFormat;

fn fixture_bytes(name: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/docling-responses")
            .join(name),
    )
    .unwrap()
}

fn corpus_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/corpus")
        .join(rel)
}

fn http_config() -> HttpConfig {
    HttpConfig {
        connect_timeout_secs: 1,
        max_retries: 2,
        backoff_initial_ms: 10,
        backoff_max_ms: 50,
        extra_ca_file: None,
    }
}

fn client_at(url: &str, backend: DoclingBackend, timeout: Duration) -> DoclingClient {
    let http = HttpService::new("docling", &http_config(), timeout, 2).unwrap();
    DoclingClient::new(http, backend, url, 600)
}

fn client(server: &MockServer, backend: DoclingBackend) -> DoclingClient {
    client_at(&server.uri(), backend, Duration::from_secs(10))
}

fn json(body: Vec<u8>) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body, "application/json")
}

fn opts(route: Route) -> ConvertOptions {
    ConvertOptions::from_config(&Config::default(), route)
}

fn request(ext: &str, route: Route) -> ConvertRequest {
    ConvertRequest::new(b"%PDF-1.7 test".to_vec(), ext, &opts(route))
}

async fn bodies(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .map(|r| String::from_utf8_lossy(&r.body).into_owned())
        .collect()
}

fn has_field(body: &str, name: &str, value: &str) -> bool {
    body.contains(&format!("name=\"{name}\"\r\n\r\n{value}\r\n"))
}

#[tokio::test]
async fn fr08_rs_request_fields_and_document() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/convert"))
        .respond_with(json(fixture_bytes("corpus/avtal-leverantor.json")))
        .mount(&server)
        .await;
    let c = client(&server, DoclingBackend::Rs);
    let resp = c.convert(&request("pdf", Route::Native)).await.unwrap();
    assert_eq!(resp.document.texts.len(), 12);
    assert!(resp.partial.is_none());
    c.convert(&request("pdf", Route::Vlm)).await.unwrap();

    let b = bodies(&server).await;
    assert_eq!(b.len(), 2);
    assert!(
        b[0].contains("name=\"file\"; filename=\"input.pdf\""),
        "{}",
        b[0]
    );
    for (k, v) in [
        ("to", "json"),
        ("images", "embedded"),
        ("do_picture_classification", "true"),
        ("do_picture_ocr", "true"),
        ("ocr_engine", "tesseract"),
        ("ocr_lang", "swe"),
        ("document_timeout", "600"),
    ] {
        assert!(has_field(&b[0], k, v), "{k}={v} missing");
    }
    assert!(!b[0].contains("name=\"pipeline\""));
    assert!(has_field(&b[1], "pipeline", "vlm"));
}

#[tokio::test]
async fn fr08_ascii_file_name_keeps_extension() {
    let mut r = request("pdf", Route::Native);
    assert_eq!(r.file_name(), "input.pdf");
    r.extension = "JPG".into();
    assert_eq!(r.file_name(), "input.jpg");
    r.extension = "ö".into();
    assert_eq!(r.file_name(), "input");
    assert_eq!(extension_for("jpeg"), "jpg");
    assert_eq!(extension_for("tiff"), "tiff");
}

#[tokio::test]
async fn nfr06_retries_on_503_then_succeeds() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(2)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(json(fixture_bytes("pdf-2-pages.json")))
        .with_priority(2)
        .mount(&server)
        .await;
    let resp = client(&server, DoclingBackend::Rs)
        .convert(&request("pdf", Route::Native))
        .await
        .unwrap();
    assert_eq!(resp.document.texts.len(), 4);
    assert_eq!(bodies(&server).await.len(), 3);
}

#[tokio::test]
async fn nfr06_retries_on_429_and_gives_up_after_max_retries() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "0"))
        .mount(&server)
        .await;
    let err = client(&server, DoclingBackend::Rs)
        .convert(&request("pdf", Route::Native))
        .await
        .unwrap_err();
    assert!(
        matches!(&err, DoclingError::Failed(m) if m.contains("429")),
        "{err}"
    );
    assert_eq!(bodies(&server).await.len(), 3, "1 attempt + 2 retries");
}

#[tokio::test]
async fn fr08_500_is_a_failure_without_retry() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500).set_body_raw(
            r#"{"error":"conversion failed","detail":"broken file"}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    let err = client(&server, DoclingBackend::Rs)
        .convert(&request("pdf", Route::Native))
        .await
        .unwrap_err();
    assert!(
        matches!(&err, DoclingError::Failed(m) if m.contains("500") && m.contains("broken file")),
        "{err}"
    );
    assert_eq!(bodies(&server).await.len(), 1);
}

#[tokio::test]
async fn fr08_422_unknown_format_is_unsupported() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(422).set_body_raw(
            fixture_bytes("error-422-unsupported-extension.json"),
            "application/json",
        ))
        .mount(&server)
        .await;
    let err = client(&server, DoclingBackend::Rs)
        .convert(&request("bin", Route::Native))
        .await
        .unwrap_err();
    assert!(
        matches!(&err, DoclingError::Unsupported(m) if m == "unrecognized extension '.bin'"),
        "{err}"
    );
    assert_eq!(bodies(&server).await.len(), 1);
}

#[tokio::test]
async fn fr08_400_is_a_failure() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(400)
                .set_body_raw(fixture_bytes("error-400-ocr-lang.json"), "application/json"),
        )
        .mount(&server)
        .await;
    let err = client(&server, DoclingBackend::Rs)
        .convert(&request("pdf", Route::Native))
        .await
        .unwrap_err();
    assert!(
        matches!(&err, DoclingError::Failed(m) if m.contains("400") && m.contains("ocr_lang")),
        "{err}"
    );
}

#[tokio::test]
async fn nfr06_timeout_is_not_retried() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(json(fixture_bytes("pdf-2-pages.json")).set_delay(Duration::from_secs(3)))
        .mount(&server)
        .await;
    let c = client_at(
        &server.uri(),
        DoclingBackend::Rs,
        Duration::from_millis(300),
    );
    let started = Instant::now();
    let err = c.convert(&request("pdf", Route::Native)).await.unwrap_err();
    assert!(
        matches!(&err, DoclingError::Http(HttpError::Timeout { .. })),
        "{err}"
    );
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(bodies(&server).await.len(), 1);
}

#[tokio::test]
async fn nfr06_unreachable_service_after_retries() {
    // En port som ingen lyssnar på.
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let c = client_at(
        &format!("http://127.0.0.1:{port}"),
        DoclingBackend::Rs,
        Duration::from_secs(5),
    );
    let err = c.ready().await.unwrap_err();
    assert!(
        matches!(&err, DoclingError::Http(HttpError::Unreachable { .. })),
        "{err}"
    );
    let err = c.convert(&request("pdf", Route::Native)).await.unwrap_err();
    assert!(matches!(&err, DoclingError::Http(_)), "{err}");
}

#[tokio::test]
async fn fr08_partial_success_header() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            json(fixture_bytes("pdf-2-pages.json"))
                .insert_header("X-Docling-Status", "partial_success")
                .insert_header("X-Docling-Errors", "page 2 timed out"),
        )
        .mount(&server)
        .await;
    let resp = client(&server, DoclingBackend::Rs)
        .convert(&request("pdf", Route::Native))
        .await
        .unwrap();
    assert_eq!(resp.partial.as_deref(), Some("page 2 timed out"));
}

#[tokio::test]
async fn fr08_batch_results_are_unsupported() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(json(fixture_bytes("corpus/arkiv-zip.json")))
        .mount(&server)
        .await;
    let err = client(&server, DoclingBackend::Rs)
        .convert(&request("zip", Route::Native))
        .await
        .unwrap_err();
    assert!(
        matches!(&err, DoclingError::Unsupported(m) if m.contains("2 dokument")),
        "{err}"
    );
}

#[tokio::test]
async fn fr08_py_backend_request_and_response() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/convert/file"))
        .respond_with(json(fixture_bytes("compat-convert-file-md-json.json")))
        .mount(&server)
        .await;
    let resp = client(&server, DoclingBackend::Py)
        .convert(&request("docx", Route::Vlm))
        .await
        .unwrap();
    let m = mapper::map_document(&resp.document, "docx", &MapOptions::default());
    assert_eq!(m.title.as_deref(), Some("Årsrapport för Västerås kommun"));
    let b = bodies(&server).await;
    assert!(b[0].contains("name=\"files\"; filename=\"input.docx\""));
    for (k, v) in [
        ("to_formats", "json"),
        ("image_export_mode", "embedded"),
        ("do_ocr", "true"),
        ("ocr_lang", "swe"),
        ("pipeline", "vlm"),
    ] {
        assert!(has_field(&b[0], k, v), "{k}={v} missing");
    }
}

#[test]
fn fr08_py_response_statuses() {
    let failure = br#"{"document":{"json_content":null},"status":"failure","errors":[{"error_message":"bad pdf"}]}"#;
    assert!(matches!(parse_py_response(failure), Err(DoclingError::Failed(m)) if m == "bad pdf"));
    let skipped = br#"{"document":null,"status":"skipped","errors":[]}"#;
    assert!(matches!(
        parse_py_response(skipped),
        Err(DoclingError::Unsupported(_))
    ));
    let partial = br#"{"document":{"json_content":{"texts":[]}},"status":"partial_success","errors":[{"error_message":"page 3"}]}"#;
    assert_eq!(
        parse_py_response(partial).unwrap().partial.as_deref(),
        Some("page 3")
    );
    let empty = br#"{"document":{"json_content":null},"status":"success","errors":[]}"#;
    assert!(matches!(
        parse_py_response(empty),
        Err(DoclingError::Failed(_))
    ));
    assert!(matches!(
        error_for_status(StatusCode::UNPROCESSABLE_ENTITY, b"{}", DoclingBackend::Py),
        DoclingError::Failed(_)
    ));
    assert!(matches!(
        error_for_status(StatusCode::UNSUPPORTED_MEDIA_TYPE, b"x", DoclingBackend::Py),
        DoclingError::Unsupported(_)
    ));
}

#[tokio::test]
async fn fr08_ready_check_waits_for_warmup() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/ready"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/ready"))
        .respond_with(json(fixture_bytes("ready.json")))
        .with_priority(2)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/health"))
        .respond_with(json(fixture_bytes("health.json")))
        .mount(&server)
        .await;
    client(&server, DoclingBackend::Rs).ready().await.unwrap();
    client(&server, DoclingBackend::Py).ready().await.unwrap();
}

// ---------------------------------------------------------------------------
// Konverteraren.

fn source(rel: &str, filetype: &str) -> SourceFile {
    let abs = corpus_path(rel);
    let size = std::fs::metadata(&abs).unwrap().len();
    SourceFile {
        abs_path: abs,
        source_path: rel.to_owned(),
        filetype: filetype.to_owned(),
        size,
        mtime: SystemTime::UNIX_EPOCH,
    }
}

fn converter(server: &MockServer) -> DoclingConverter {
    DoclingConverter::new(
        Arc::new(client(server, DoclingBackend::Rs)),
        Route::Native,
        MapOptions::default(),
    )
}

#[tokio::test]
async fn fr11_standalone_png_is_one_image_with_original_bytes() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(json(fixture_bytes("corpus/organisationsschema.json")))
        .mount(&server)
        .await;
    let file = source("bilder/organisationsschema.png", "png");
    let doc = converter(&server)
        .convert(&file, &opts(Route::Native))
        .await
        .unwrap();
    assert_eq!(doc.status, DocStatus::Ok);
    assert_eq!(doc.backend, "rs");
    assert_eq!(doc.blocks.len(), 1, "{:?}", doc.blocks);
    let Block::Image(img) = &doc.blocks[0] else {
        panic!("expected image block");
    };
    assert_eq!(img.data.bytes, std::fs::read(&file.abs_path).unwrap());
    let text = img.text.as_deref().unwrap();
    assert!(text.contains("Kerstin Ålund") && text.contains("Lennart Hägg"));
    assert!(bodies(&server).await[0].contains("filename=\"input.png\""));
}

#[tokio::test]
async fn fr05_multipage_tiff_is_split_and_gets_page_markers() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(json(fixture_bytes("corpus/skannad-sida.json")))
        .mount(&server)
        .await;
    let file = source("bilder/skannad-sida.tiff", "tiff");
    let doc = converter(&server)
        .convert(&file, &opts(Route::Native))
        .await
        .unwrap();
    assert_eq!(doc.counts.pages, Some(2));
    assert_eq!(doc.blocks.len(), 4);
    for (i, page) in [1u32, 2].iter().enumerate() {
        assert_eq!(doc.blocks[i * 2], Block::Loc(Location::Page(*page)));
        let Block::Image(img) = &doc.blocks[i * 2 + 1] else {
            panic!("expected image");
        };
        assert_eq!(ImageFormat::detect(&img.data.bytes), Some(ImageFormat::Png));
        assert!(img.text.as_deref().unwrap().contains("Kiruna"));
    }
    let b = bodies(&server).await;
    assert_eq!(b.len(), 2);
    assert!(b.iter().all(|b| b.contains("filename=\"input.png\"")));
}

#[tokio::test]
async fn fr08_document_conversion_and_unsupported_and_unreachable() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(json(fixture_bytes("corpus/protokoll-styrgrupp.json")))
        .mount(&server)
        .await;
    let file = source("mötesanteckningar/protokoll-styrgrupp.docx", "docx");
    let doc = converter(&server)
        .convert(&file, &opts(Route::Native))
        .await
        .unwrap();
    assert_eq!((doc.route, doc.status), (Route::Native, DocStatus::Ok));
    assert_eq!(
        doc.title.as_deref(),
        Some("Protokoll styrgruppsmöte 2024-09-12")
    );
    assert_eq!(
        doc.versions.get("docling_document").map(String::as_str),
        Some("1.12.0")
    );
    assert_eq!(doc.images().count(), 1);

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(422).set_body_raw(
            r#"{"error":"unrecognized extension '.dwg'","detail":"unrecognized extension '.dwg'"}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    let file = source("övrigt/ritning.dwg", "dwg");
    let doc = converter(&server)
        .convert(&file, &opts(Route::Native))
        .await
        .unwrap();
    assert_eq!(doc.status, DocStatus::Unsupported);
    assert_eq!(doc.backend, "rs");
    assert!(doc.status_reason.unwrap().contains(".dwg"));

    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let conv = DoclingConverter::new(
        Arc::new(client_at(
            &format!("http://127.0.0.1:{port}"),
            DoclingBackend::Rs,
            Duration::from_secs(5),
        )),
        Route::Native,
        MapOptions::default(),
    );
    let err = conv
        .convert(
            &source("bilder/organisationsschema.png", "png"),
            &opts(Route::Native),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("kunde inte nås"), "{err}");
    assert!(
        conv.preflight()
            .await
            .unwrap_err()
            .contains("not reachable")
    );
}

#[tokio::test]
async fn wp6_vlm_request_carries_selected_model() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/convert"))
        .respond_with(json(fixture_bytes("vlm-mock-scanned.json")))
        .mount(&server)
        .await;
    let c = client(&server, DoclingBackend::Rs);
    let mut cfg = Config::default();
    cfg.vlm.model = VlmModel::B2;
    let vlm = ConvertOptions::from_config(&cfg, Route::Vlm);
    c.convert(&ConvertRequest::new(b"%PDF-1.7".to_vec(), "pdf", &vlm))
        .await
        .unwrap();
    c.convert(&request("pdf", Route::Native)).await.unwrap();
    let b = bodies(&server).await;
    assert!(has_field(&b[0], "pipeline", "vlm"));
    assert!(has_field(
        &b[0],
        "vlm_model",
        "ibm-granite/granite-docling-v2-2b"
    ));
    assert!(!b[1].contains("vlm_model"), "{}", b[1]);
}

/// Granskningsfix 14: Doclings svar läses med en övre gräns; större svar blir `Failed`
/// utan att hela kroppen tas in.
#[tokio::test]
async fn review_14_docling_response_over_limit_fails() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(json(vec![b' '; 10_000]))
        .mount(&server)
        .await;
    let err = client(&server, DoclingBackend::Rs)
        .with_max_response_bytes(1_000)
        .convert(&request("pdf", Route::Native))
        .await
        .unwrap_err();
    assert!(
        matches!(&err, DoclingError::Failed(m) if m.contains("max_response_bytes")),
        "{err}"
    );
}

/// Granskningsfix 5: 503 även efter omförsöken är ett transportfel (`Unavailable`), som
/// konverteraren ger vidare som `ConvertError::Unavailable` (dokumentet försöks igen).
#[tokio::test]
async fn review_05_503_after_retries_is_unavailable() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    let err = client(&server, DoclingBackend::Rs)
        .convert(&request("pdf", Route::Native))
        .await
        .unwrap_err();
    assert!(matches!(&err, DoclingError::Unavailable(_)), "{err}");
    // Konverteringsvägen: anslutningsfel ger Unavailable.
    let unreachable = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", l.local_addr().unwrap())
    };
    let c = client_at(&unreachable, DoclingBackend::Rs, Duration::from_secs(2));
    let e = c.convert(&request("pdf", Route::Native)).await.unwrap_err();
    assert!(matches!(e, DoclingError::Http(_)), "{e}");
}

/// Granskningsfix 5: konverteraren ger `ConvertError::Unavailable` när Docling svarar
/// 503 efter omförsöken, så att pipelinen kan markera dokumentet för omförsök.
#[tokio::test]
async fn review_05_converter_maps_503_to_unavailable() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    let file = source("bilder/organisationsschema.png", "png");
    let err = converter(&server)
        .convert(&file, &opts(Route::Native))
        .await
        .unwrap_err();
    assert!(matches!(err, ConvertError::Unavailable(_)), "{err}");
}

/// Multipart-fält i en kropp med binära byte (`body_string_contains` kräver UTF-8).
struct FormField(&'static str, &'static str);

impl wiremock::Match for FormField {
    fn matches(&self, request: &wiremock::Request) -> bool {
        has_field(&String::from_utf8_lossy(&request.body), self.0, self.1)
    }
}

fn vlm_converter(server: &MockServer) -> DoclingConverter {
    DoclingConverter::new(
        Arc::new(client(server, DoclingBackend::Rs)),
        Route::Vlm,
        MapOptions::default(),
    )
}

fn vlm_opts(page_count_hint: Option<u32>) -> ConvertOptions {
    ConvertOptions {
        page_count_hint,
        ..opts(Route::Vlm)
    }
}

/// Docling-mock med riktiga svar från docling-rs + Granite 500M (tom `prov`): hela
/// dokumentet utan `pages`, och sida 1 och 2 med `pages=N-N`.
async fn granite_docling_mock() -> MockServer {
    let server = MockServer::start().await;
    for (pages, name) in [
        ("1-1", "vlm-granite-500m-page1.json"),
        ("2-2", "vlm-granite-500m-page2.json"),
    ] {
        Mock::given(method("POST"))
            .and(path("/v1/convert"))
            .and(FormField("pages", pages))
            .respond_with(json(fixture_bytes(name)))
            .with_priority(1)
            .mount(&server)
            .await;
    }
    Mock::given(method("POST"))
        .and(path("/v1/convert"))
        .respond_with(json(fixture_bytes("vlm-granite-500m-scanned.json")))
        .with_priority(5)
        .mount(&server)
        .await;
    server
}

/// Sidmarkören närmast ovanför stycket som innehåller `needle`.
fn page_of(blocks: &[Block], needle: &str) -> Option<u32> {
    let mut page = None;
    for b in blocks {
        match b {
            Block::Loc(Location::Page(n)) => page = Some(*n),
            Block::Paragraph(t) | Block::Heading { text: t, .. } if t.contains(needle) => {
                return page;
            }
            _ => {}
        }
    }
    None
}

/// WP10 (fel 6.1 i docs/steg0-cpu-runners.md): riktig Granite-utdata ger tom `prov` i
/// docling-rs, så VLM-vägen konverterar sida för sida och sätter `page=N` själv.
#[tokio::test]
async fn wp10_vlm_page_markers() {
    let server = granite_docling_mock().await;
    let file = source("avtal/skannat-avtal.pdf", "pdf");

    // Den riktiga modellens svar för hela dokumentet saknar lägen helt.
    let whole: DoclingDocument =
        serde_json::from_slice(&fixture_bytes("vlm-granite-500m-scanned.json")).unwrap();
    let mapped = mapper::map_document(&whole, "pdf", &MapOptions::default());
    assert!(!mapped.blocks.iter().any(|b| matches!(b, Block::Loc(_))));
    assert_eq!(mapped.counts.pages, Some(2));

    // Med känt sidantal (native-passet): ett anrop per sida.
    let doc = vlm_converter(&server)
        .convert(&file, &vlm_opts(Some(2)))
        .await
        .unwrap();
    assert_eq!(doc.status, DocStatus::Ok, "{:?}", doc.status_reason);
    assert_eq!(doc.route, Route::Vlm);
    assert_eq!(doc.counts.pages, Some(2));
    assert_eq!(doc.blocks.first(), Some(&Block::Loc(Location::Page(1))));
    assert_eq!(page_of(&doc.blocks, "TILLÄGGSAVTAL NR 7"), Some(1));
    assert_eq!(page_of(&doc.blocks, "Storgatan 12 i Skellefteå"), Some(1));
    assert_eq!(page_of(&doc.blocks, "NYCKELKVITTENS"), Some(2));
    assert_eq!(page_of(&doc.blocks, "Björn Säterberg"), Some(2));
    assert_eq!(doc.title.as_deref(), Some("TILLÄGGSAVTAL NR 7"));
    assert_eq!(
        doc.versions.get("vlm_model").map(String::as_str),
        Some("ibm-granite/granite-docling-v2-500m")
    );
    let b = bodies(&server).await;
    assert_eq!(b.len(), 2, "one request per page");
    assert!(b.iter().all(|body| has_field(body, "pipeline", "vlm")));
    assert!(b.iter().any(|body| has_field(body, "pages", "1-1")));
    assert!(b.iter().any(|body| has_field(body, "pages", "2-2")));

    // Utan känt sidantal: ett anrop för hela dokumentet, sedan sida för sida eftersom
    // svaret saknar lägen och har två sidor.
    let server = granite_docling_mock().await;
    let doc = vlm_converter(&server)
        .convert(&file, &vlm_opts(None))
        .await
        .unwrap();
    assert_eq!(page_of(&doc.blocks, "Björn Säterberg"), Some(2));
    let b = bodies(&server).await;
    assert_eq!(b.len(), 3);
    assert!(!b[0].contains("name=\"pages\""));

    // Native-vägen påverkas inte (inga pages-anrop).
    let server = granite_docling_mock().await;
    converter(&server)
        .convert(&file, &opts(Route::Native))
        .await
        .unwrap();
    assert!(!bodies(&server).await[0].contains("name=\"pages\""));
}

/// WP10: en sida utan lägen får `page=1`; misslyckas en av flera sidor blir dokumentet
/// `partial`, och ett transportfel ger `Unavailable` (försöks igen).
#[tokio::test]
async fn wp10_vlm_single_page_and_page_failures() {
    let file = source("avtal/skannat-avtal.pdf", "pdf");

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(json(fixture_bytes("vlm-granite-500m-page1.json")))
        .mount(&server)
        .await;
    let doc = vlm_converter(&server)
        .convert(&file, &vlm_opts(Some(1)))
        .await
        .unwrap();
    assert_eq!(doc.blocks.first(), Some(&Block::Loc(Location::Page(1))));
    assert_eq!(page_of(&doc.blocks, "Storgatan"), Some(1));

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(FormField("pages", "2-2"))
        .respond_with(
            ResponseTemplate::new(422)
                .set_body_string(r#"{"error":"parse error: vlm: all 1 pages failed"}"#),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(json(fixture_bytes("vlm-granite-500m-page1.json")))
        .with_priority(5)
        .mount(&server)
        .await;
    let doc = vlm_converter(&server)
        .convert(&file, &vlm_opts(Some(2)))
        .await
        .unwrap();
    assert_eq!(doc.status, DocStatus::Partial);
    assert!(
        doc.status_reason.as_deref().unwrap().contains("sida 2"),
        "{:?}",
        doc.status_reason
    );
    assert_eq!(page_of(&doc.blocks, "Storgatan"), Some(1));

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(422).set_body_string(r#"{"error":"vlm failed"}"#))
        .mount(&server)
        .await;
    let doc = vlm_converter(&server)
        .convert(&file, &vlm_opts(Some(2)))
        .await
        .unwrap();
    assert_eq!(doc.status, DocStatus::Unsupported, "all pages unsupported");

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(FormField("pages", "1-1"))
        .respond_with(ResponseTemplate::new(503))
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(json(fixture_bytes("vlm-granite-500m-page2.json")))
        .with_priority(5)
        .mount(&server)
        .await;
    let err = vlm_converter(&server)
        .convert(&file, &vlm_opts(Some(2)))
        .await
        .unwrap_err();
    assert!(matches!(err, ConvertError::Unavailable(_)), "{err}");
}
