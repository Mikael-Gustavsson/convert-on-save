//! Tester för [`SvgProcessor`] mot `mock-openai` in-process (FR-09, FR-10, FR-16).

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Mutex;

use mock_openai::{MockConfig, Mode, Recorded, SvgBehavior};
use serde_json::Value;

use super::*;
use crate::config::Config;
use crate::model::Classification;

fn fixture(rel: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures")
            .join(rel),
    )
    .unwrap()
}

fn diagram() -> ImageData {
    ImageData {
        bytes: fixture("corpus/bilder/organisationsschema.png"),
        mime: "image/png".into(),
    }
}

fn photo() -> ImageData {
    ImageData {
        bytes: fixture("corpus/bilder/fjällbild.jpg"),
        mime: "image/jpeg".into(),
    }
}

/// Uppslagning som pipelinens: `base` (indexet) och det som skapats i körningen.
#[derive(Default)]
struct Lookup {
    base: Vec<AssetRecord>,
    created: Mutex<Vec<AssetRecord>>,
}

impl Lookup {
    fn with_base(base: Vec<AssetRecord>) -> Self {
        Self {
            base,
            created: Mutex::default(),
        }
    }

    fn all(&self) -> Vec<AssetRecord> {
        let mut v = self.created.lock().unwrap().clone();
        v.extend(self.base.iter().cloned());
        v
    }
}

impl AssetLookup for Lookup {
    fn find_raster(&self, sha: &str) -> Option<AssetRecord> {
        self.all()
            .into_iter()
            .find(|a| a.mode == AssetMode::Raster && a.image_sha256 == sha)
    }
    fn find_vector(&self, sha: &str, params: &str) -> Option<AssetRecord> {
        self.all().into_iter().find(|a| {
            a.mode == AssetMode::Vector
                && a.image_sha256 == sha
                && a.svg_params.as_deref() == Some(params)
        })
    }
    fn find_vector_by_image(&self, sha: &str) -> Option<AssetRecord> {
        self.base
            .iter()
            .find(|a| a.mode == AssetMode::Vector && a.image_sha256 == sha)
            .cloned()
    }
    fn is_new(&self, id: &Id) -> bool {
        self.created.lock().unwrap().iter().any(|a| a.key == *id)
    }
    fn remember(&self, asset: &AssetRecord) -> AssetRecord {
        let mut c = self.created.lock().unwrap();
        c.retain(|a| a.key != asset.key);
        c.insert(0, asset.clone());
        asset.clone()
    }
    fn replace(&self, asset: &AssetRecord) {
        self.remember(asset);
    }
}

async fn start(svg: SvgBehavior, huge: usize) -> (SocketAddr, Recorded) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut cfg = MockConfig::new(Mode::Svg);
    cfg.svg = svg;
    cfg.huge_bytes = huge;
    let recorded = Recorded::default();
    tokio::spawn(mock_openai::serve_recorded(listener, cfg, recorded.clone()));
    (addr, recorded)
}

fn config(addr: SocketAddr) -> Config {
    let mut c = Config::default();
    c.svg.url = format!("http://{addr}/v1");
    c.http.max_retries = 0;
    c
}

fn processor(c: &Config) -> SvgProcessor {
    SvgProcessor::from_config(c).unwrap()
}

fn ctx<'a>(dst: &'a Path, assets: &'a dyn AssetLookup) -> ImageContext<'a> {
    ImageContext {
        dst,
        source_path: "bilder/x.png",
        min_side_px: 32,
        no_svg: false,
        force_svg: false,
        classification: None,
        assets,
    }
}

fn requests(r: &Recorded) -> Vec<Value> {
    r.lock().unwrap().clone()
}

#[tokio::test]
async fn fr09_diagram_becomes_svg_with_metadata_and_reference_request() {
    let (addr, rec) = start(SvgBehavior::Ok, 0).await;
    let c = config(addr);
    let p = processor(&c);
    let dir = tempfile::tempdir().unwrap();
    let lookup = Lookup::default();
    let out = p
        .process(&diagram(), &ctx(dir.path(), &lookup))
        .await
        .unwrap();
    assert_eq!(out.status, ImageStatus::Stored { reused: false });
    assert_eq!(out.vector_failed, None);
    let a = out.asset.unwrap();
    assert_eq!(a.mode, AssetMode::Vector);
    assert_eq!(a.kind, AssetKind::Diagram);
    assert_eq!(a.status, AssetStatus::Ok);
    assert_eq!(a.format, "svg");
    assert_eq!((a.width, a.height), (1200, 760));
    assert_eq!(a.svg_params.as_deref(), Some(p.params()));
    assert_eq!(
        a.model.as_deref(),
        Some("baidu/Unlimited-SVG@b639846504cd82058351bd2db65da17c4a848b6c")
    );
    assert_eq!(a.temperature, Some(0.0));
    assert!(a.path.ends_with(".svg") && a.path.starts_with("_assets/"));
    let svg = std::fs::read_to_string(dir.path().join(&a.path)).unwrap();
    assert_eq!(a.bytes, svg.len() as u64);
    assert!(svg.starts_with("<svg"), "{svg}");
    assert!(
        svg.contains(&format!(
            "<metadata>{{\"asset\":\"{}\",\"tool\":\"docmirror\",\"version\":\"{}\"}}</metadata>",
            a.key,
            env!("CARGO_PKG_VERSION")
        )),
        "{svg}"
    );
    assert!(
        !svg.contains("bilder/x.png"),
        "the source must never be in the SVG"
    );
    crate::svg_validate::validate(&svg, u64::MAX).unwrap();

    // Anropet: som Unlimited-SVG:s infer_vllm.py.
    let reqs = requests(&rec);
    assert_eq!(reqs.len(), 1);
    let r = &reqs[0];
    assert_eq!(r["model"], "Unlimited-SVG");
    assert_eq!(r["temperature"], 0.0);
    assert_eq!(r["top_p"], 1);
    assert_eq!(r["max_tokens"], 30000);
    let content = &r["messages"][0]["content"];
    assert_eq!(content[0]["type"], "image_url");
    assert_eq!(content[1]["text"], "<image> SVG:");
    let url = content[0]["image_url"]["url"].as_str().unwrap();
    assert!(url.starts_with("data:image/png;base64,"));
    let png = crate::clients::docling::mapper::decode_data_uri(url)
        .unwrap()
        .1;
    let img = image::load_from_memory(&png).unwrap();
    assert_eq!((img.width(), img.height()), (2048, 2048));
}

#[tokio::test]
async fn fr10_photo_and_no_svg_stay_raster_without_requests() {
    let (addr, rec) = start(SvgBehavior::Ok, 0).await;
    let c = config(addr);
    let p = processor(&c);
    let dir = tempfile::tempdir().unwrap();
    let lookup = Lookup::default();
    let photo = photo();
    let out = p.process(&photo, &ctx(dir.path(), &lookup)).await.unwrap();
    let a = out.asset.unwrap();
    assert_eq!(
        (a.mode, a.kind, a.status),
        (AssetMode::Raster, AssetKind::Photo, AssetStatus::Ok)
    );
    assert_eq!(
        std::fs::read(dir.path().join(&a.path)).unwrap(),
        photo.bytes
    );

    // --no-svg: diagrammet blir raster men får sin klass.
    let mut cx = ctx(dir.path(), &lookup);
    cx.no_svg = true;
    let out = p.process(&diagram(), &cx).await.unwrap();
    let a = out.asset.unwrap();
    assert_eq!((a.mode, a.kind), (AssetMode::Raster, AssetKind::Diagram));

    // Doclings klass vinner: "photograph" på ett diagram ger raster.
    let class = Classification {
        class: "photograph".into(),
        confidence: Some(0.9),
    };
    let lookup2 = Lookup::default();
    let mut cx = ctx(dir.path(), &lookup2);
    cx.classification = Some(&class);
    let out = p.process(&diagram(), &cx).await.unwrap();
    assert_eq!(out.asset.unwrap().kind, AssetKind::Photo);

    // Under tröskeln: överhoppad.
    let ikon = ImageData {
        bytes: fixture("corpus/bilder/ikon.png"),
        mime: "image/png".into(),
    };
    let out = p.process(&ikon, &ctx(dir.path(), &lookup)).await.unwrap();
    assert!(matches!(out.status, ImageStatus::Skipped { .. }));
    assert!(requests(&rec).is_empty());
}

#[tokio::test]
async fn fr09_broken_svg_retries_once_then_falls_back_to_raster() {
    let (addr, rec) = start(SvgBehavior::Broken, 0).await;
    let c = config(addr);
    let p = processor(&c);
    let dir = tempfile::tempdir().unwrap();
    let lookup = Lookup::default();
    let img = diagram();
    let out = p.process(&img, &ctx(dir.path(), &lookup)).await.unwrap();
    assert!(out.vector_failed.is_some());
    let a = out.asset.unwrap();
    assert_eq!(a.mode, AssetMode::Raster);
    assert_eq!(a.status, AssetStatus::VectorFailed);
    assert_eq!(a.kind, AssetKind::Diagram);
    assert_eq!(a.svg_params.as_deref(), Some(p.params()));
    assert!(a.path.ends_with(".png"));
    assert_eq!(std::fs::read(dir.path().join(&a.path)).unwrap(), img.bytes);
    let temps: Vec<Value> = requests(&rec)
        .iter()
        .map(|r| r["temperature"].clone())
        .collect();
    assert_eq!(temps, [serde_json::json!(0.0), serde_json::json!(0.3)]);

    // Samma bild igen (samma svg_params): inget nytt försök, samma asset, fortfarande
    // vector_failed (dokumentet blir partial).
    let again = p.process(&img, &ctx(dir.path(), &lookup)).await.unwrap();
    assert_eq!(again.asset.unwrap().key, a.key);
    assert!(again.vector_failed.is_some());
    assert_eq!(requests(&rec).len(), 2);

    // Nästa körning med --force-svg: nya försök.
    let next = Lookup::with_base(lookup.all());
    let mut cx = ctx(dir.path(), &next);
    cx.force_svg = true;
    let forced = p.process(&img, &cx).await.unwrap();
    assert!(forced.vector_failed.is_some());
    assert_eq!(requests(&rec).len(), 4);
}

#[tokio::test]
async fn fr09_first_broken_then_ok_uses_retry_temperature() {
    let (addr, rec) = start(SvgBehavior::FirstBrokenThenOk, 0).await;
    let c = config(addr);
    let p = processor(&c);
    let dir = tempfile::tempdir().unwrap();
    let lookup = Lookup::default();
    let out = p
        .process(&diagram(), &ctx(dir.path(), &lookup))
        .await
        .unwrap();
    let a = out.asset.unwrap();
    assert_eq!(a.mode, AssetMode::Vector);
    assert_eq!(a.temperature, Some(0.3));
    assert_eq!(requests(&rec).len(), 2);
}

#[tokio::test]
async fn fr09_oversized_svg_falls_back() {
    let (addr, rec) = start(SvgBehavior::Huge, 4096).await;
    let mut c = config(addr);
    c.svg.max_svg_bytes = 2048;
    let p = processor(&c);
    let dir = tempfile::tempdir().unwrap();
    let lookup = Lookup::default();
    let out = p
        .process(&diagram(), &ctx(dir.path(), &lookup))
        .await
        .unwrap();
    assert!(
        out.vector_failed
            .as_deref()
            .unwrap()
            .contains("limit is 2048")
    );
    assert_eq!(out.asset.unwrap().status, AssetStatus::VectorFailed);
    assert_eq!(requests(&rec).len(), 2);
}

#[tokio::test]
async fn fr16_dedup_force_svg_keeps_id_and_params_change_regenerates() {
    let (addr, rec) = start(SvgBehavior::Ok, 0).await;
    let c = config(addr);
    let p = processor(&c);
    let dir = tempfile::tempdir().unwrap();
    let lookup = Lookup::default();
    let img = diagram();
    let first = p
        .process(&img, &ctx(dir.path(), &lookup))
        .await
        .unwrap()
        .asset
        .unwrap();

    // Samma körning: återanvänds.
    let again = p.process(&img, &ctx(dir.path(), &lookup)).await.unwrap();
    assert_eq!(again.status, ImageStatus::Stored { reused: true });
    assert_eq!(again.asset.unwrap().key, first.key);
    assert_eq!(requests(&rec).len(), 1);

    // Nästa körning (indexet har assetet): återanvänds utan anrop.
    let next = Lookup::with_base(vec![first.clone()]);
    let out = p.process(&img, &ctx(dir.path(), &next)).await.unwrap();
    assert_eq!(out.status, ImageStatus::Stored { reused: true });
    assert_eq!(requests(&rec).len(), 1);

    // --force-svg: nytt anrop, samma id och sökväg; en gång per körning.
    let forced_run = Lookup::with_base(vec![first.clone()]);
    let mut cx = ctx(dir.path(), &forced_run);
    cx.force_svg = true;
    let out = p.process(&img, &cx).await.unwrap();
    assert_eq!(out.status, ImageStatus::Stored { reused: false });
    let a = out.asset.unwrap();
    assert_eq!((a.key, a.path.clone()), (first.key, first.path.clone()));
    assert_eq!(requests(&rec).len(), 2);
    let out = p.process(&img, &cx).await.unwrap();
    assert_eq!(out.status, ImageStatus::Stored { reused: true });
    assert_eq!(requests(&rec).len(), 2);

    // Saknad fil: genereras om under samma id.
    std::fs::remove_file(dir.path().join(&first.path)).unwrap();
    let missing = Lookup::with_base(vec![first.clone()]);
    let out = p.process(&img, &ctx(dir.path(), &missing)).await.unwrap();
    assert_eq!(out.asset.unwrap().key, first.key);
    assert!(dir.path().join(&first.path).is_file());
    assert_eq!(requests(&rec).len(), 3);

    // Ändrade svg_params (annan temperatur): genereras om, id:t behålls.
    let mut c2 = c.clone();
    c2.svg.temperature = 0.1;
    let p2 = processor(&c2);
    assert_ne!(p2.params(), p.params());
    let changed = Lookup::with_base(vec![first.clone()]);
    let out = p2.process(&img, &ctx(dir.path(), &changed)).await.unwrap();
    let a = out.asset.unwrap();
    assert_eq!(a.key, first.key);
    assert_eq!(a.svg_params.as_deref(), Some(p2.params()));
    assert_eq!(a.temperature, Some(0.1));
    assert_eq!(requests(&rec).len(), 4);
}

#[tokio::test]
async fn fr09_unreachable_worker_falls_back_without_recording_params() {
    // En port som ingen lyssnar på.
    let addr = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap()
    };
    let c = config(addr);
    let p = processor(&c);
    let dir = tempfile::tempdir().unwrap();
    let lookup = Lookup::default();
    let out = p
        .process(&diagram(), &ctx(dir.path(), &lookup))
        .await
        .unwrap();
    assert!(out.vector_failed.is_some());
    let a = out.asset.unwrap();
    assert_eq!(a.status, AssetStatus::VectorFailed);
    assert_eq!(a.svg_params, None, "transport errors are retried next time");
    assert!(p.preflight().await.is_err());
}

#[tokio::test]
async fn fr09_preflight_checks_served_model() {
    let (addr, _) = start(SvgBehavior::Ok, 0).await;
    let c = config(addr);
    assert_eq!(processor(&c).preflight().await, Ok(()));
    let mut wrong = c.clone();
    wrong.svg.model = "Other-SVG".into();
    let err = processor(&wrong).preflight().await.unwrap_err();
    assert!(err.contains("svg-worker model check failed"), "{err}");
    // Avstängd SVG: inget att kontrollera.
    let mut off = c;
    off.svg.enabled = false;
    off.svg.url = "http://127.0.0.1:1/v1".into();
    assert_eq!(processor(&off).preflight().await, Ok(()));
}

#[test]
fn fr16_svg_params_stable_and_sensitive() {
    let c = Config::default();
    let base = svg_params(&c.svg);
    assert_eq!(base.len(), 16);
    assert_eq!(base, svg_params(&c.svg));
    let mut s = c.svg.clone();
    s.max_tokens = 100;
    assert_ne!(svg_params(&s), base);
    let mut s = c.svg.clone();
    s.model_revision = "x".into();
    assert_ne!(svg_params(&s), base);
    let mut s = c.svg.clone();
    s.max_svg_bytes = 1;
    assert_ne!(svg_params(&s), base);
    // URL, tidsgräns och samtidighet påverkar inte resultatet.
    let mut s = c.svg.clone();
    s.url = "http://other:1/v1".into();
    s.timeout_secs = 1;
    s.max_concurrency = 3;
    assert_eq!(svg_params(&s), base);
}

/// Granskningsfix 5: transportfel (tjänsten nås inte) markerar bilden för omförsök;
/// ett ogiltigt modellsvar gör det inte.
#[tokio::test]
async fn review_05_transport_failure_marks_needs_retry_but_invalid_svg_does_not() {
    let addr = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap()
    };
    let p = processor(&config(addr));
    let dir = tempfile::tempdir().unwrap();
    let lookup = Lookup::default();
    let out = p
        .process(&diagram(), &ctx(dir.path(), &lookup))
        .await
        .unwrap();
    assert!(
        out.needs_retry,
        "unreachable svg-worker is a transport failure"
    );
    assert!(out.vector_failed.unwrap().contains("försöks igen"));

    let (addr, _) = start(SvgBehavior::Broken, 0).await;
    let p = processor(&config(addr));
    let lookup = Lookup::default();
    let out = p
        .process(&diagram(), &ctx(dir.path(), &lookup))
        .await
        .unwrap();
    assert!(out.vector_failed.is_some());
    assert!(!out.needs_retry, "invalid model output is not retried");
}

/// Granskningsfix 10: misslyckas vektoriseringen för en bild som redan har ett
/// rasterasset (t.ex. från en körning med `--no-svg`) uppdateras den posten till
/// `vector_failed` med aktuella `svg_params`, så att anropet inte upprepas.
#[tokio::test]
async fn review_10_failed_vectorization_updates_existing_raster_record() {
    let (addr, rec) = start(SvgBehavior::Broken, 0).await;
    let c = config(addr);
    let p = processor(&c);
    let dir = tempfile::tempdir().unwrap();
    let img = diagram();

    // Körning med --no-svg: raster med status ok och utan svg_params.
    let first = Lookup::default();
    let mut cx = ctx(dir.path(), &first);
    cx.no_svg = true;
    let raster = p.process(&img, &cx).await.unwrap().asset.unwrap();
    assert_eq!(
        (raster.status, raster.svg_params.clone()),
        (AssetStatus::Ok, None)
    );
    assert_eq!(requests(&rec).len(), 0);

    // Nästa körning med SVG: två anrop, ogiltigt svar, samma asset blir vector_failed.
    let second = Lookup::with_base(vec![raster.clone()]);
    let out = p.process(&img, &ctx(dir.path(), &second)).await.unwrap();
    let a = out.asset.unwrap();
    assert_eq!(a.key, raster.key);
    assert_eq!(a.path, raster.path);
    assert_eq!(a.status, AssetStatus::VectorFailed);
    assert_eq!(a.svg_params.as_deref(), Some(p.params()));
    assert!(!out.needs_retry);
    assert_eq!(requests(&rec).len(), 2);

    // Körningen därefter (indexet har den uppdaterade posten): inget nytt anrop.
    let third = Lookup::with_base(second.all());
    let out = p.process(&img, &ctx(dir.path(), &third)).await.unwrap();
    assert_eq!(out.asset.unwrap().key, raster.key);
    assert!(out.vector_failed.is_some());
    assert_eq!(requests(&rec).len(), 2);
}

/// Granskningsfix 14: svaret från svg-worker läses med en övre gräns; ett för stort svar
/// är ett ogiltigt modellsvar (inget transportfel).
#[tokio::test]
async fn review_14_svg_response_over_limit_is_rejected() {
    use crate::clients::svg::{SvgClient, SvgClientError};
    let (addr, _) = start(SvgBehavior::Huge, 64 * 1024).await;
    let c = config(addr);
    let http = crate::clients::http::HttpService::new(
        "svg-worker",
        &c.http,
        std::time::Duration::from_secs(10),
        1,
    )
    .unwrap();
    let client = SvgClient::new(http, &c.svg.url, &c.svg.model).with_max_response_bytes(4096);
    let err = client
        .complete("data:image/png;base64,AAAA", 0.0, 100)
        .await
        .unwrap_err();
    assert!(
        matches!(err, SvgClientError::TooLarge { limit: 4096 }),
        "{err}"
    );
}

/// Mock som sover från start, med händelselogg (WP11.2).
async fn start_asleep(wake_delay_ms: u64) -> (SocketAddr, mock_openai::Events) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut cfg = MockConfig::new(Mode::Svg);
    cfg.start_asleep = true;
    cfg.wake_delay_ms = wake_delay_ms;
    let events = mock_openai::Events::default();
    tokio::spawn(mock_openai::serve_with_events(
        listener,
        cfg,
        Recorded::default(),
        events.clone(),
    ));
    (addr, events)
}

fn gated(c: &mut Config, wake_timeout_secs: u64) -> SvgProcessor {
    c.svg.gate.backend = crate::config::GateBackend::VllmSleep;
    c.svg.gate.idle_secs = 0;
    c.svg.gate.wake_timeout_secs = wake_timeout_secs;
    let gate = ModelGate::svg(c).unwrap();
    assert!(gate.is_some());
    processor(c).with_gate(gate)
}

#[tokio::test]
async fn wp11_sleeping_svg_worker_is_woken_before_the_call() {
    let (addr, events) = start_asleep(20).await;
    let mut c = config(addr);
    let p = gated(&mut c, 5);
    let dir = tempfile::tempdir().unwrap();
    let lookup = Lookup::default();
    let out = p
        .process(&diagram(), &ctx(dir.path(), &lookup))
        .await
        .unwrap();
    assert_eq!(out.vector_failed, None);
    assert_eq!(out.asset.unwrap().mode, AssetMode::Vector);
    assert_eq!(
        *events.lock().unwrap(),
        vec!["wake_up".to_owned(), "chat".to_owned()]
    );
}

#[tokio::test]
async fn wp11_wake_timeout_keeps_raster_and_needs_retry() {
    let (addr, events) = start_asleep(3000).await;
    let mut c = config(addr);
    let p = gated(&mut c, 1);
    let dir = tempfile::tempdir().unwrap();
    let lookup = Lookup::default();
    let out = p
        .process(&diagram(), &ctx(dir.path(), &lookup))
        .await
        .unwrap();
    assert!(out.needs_retry, "a service that did not wake is retried");
    let a = out.asset.unwrap();
    assert_eq!(a.mode, AssetMode::Raster);
    assert_eq!(a.status, AssetStatus::VectorFailed);
    assert_eq!(a.svg_params, None, "not remembered as a model failure");
    assert!(
        !events.lock().unwrap().iter().any(|e| e.starts_with("chat")),
        "no call to a sleeping service"
    );
}
