//! `docmirror evaluate` mot korpusen med `MockConverter` och SVG-vägen mot `mock-openai`
//! in-process (FR-21).

#![allow(clippy::unwrap_used)]

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::fixtures;
use docmirror::cli::evaluate_exit_code;
use docmirror::config::{Config, VlmModel};
use docmirror::converters::{ConverterRegistry, MockConverter};
use docmirror::evaluate::{self, EvaluateError, EvaluateOptions};
use docmirror::images::RasterProcessor;
use docmirror::images::vector::SvgProcessor;
use docmirror::pipeline::Services;
use mock_openai::{MockConfig, Mode};

const QUESTIONS: &str = r#"{"id": "h1", "question": "Träff", "keywords": ["mockinnehåll i avtal 2024 – leverantör.pdf"], "expected_source": "avtal/Avtal 2024 – leverantör.pdf", "expected_loc": {"page": 1}, "via": "text"}
{"id": "h2", "question": "Bildtext", "keywords": ["Bildtext organisationsschema.png"], "expected_source": "bilder/organisationsschema.png", "expected_loc": null, "via": "image-text"}
{"id": "m1", "question": "Fel läge", "keywords": ["Mockinnehåll i Avtal 2024 – leverantör.pdf"], "expected_source": "avtal/Avtal 2024 – leverantör.pdf", "expected_loc": {"page": 2}, "via": "text"}
{"id": "m2", "question": "Fel källa", "keywords": ["Mockinnehåll i budget.xlsx"], "expected_source": "övrigt/data.csv", "expected_loc": null, "via": "table"}
{"id": "m3", "question": "Saknas", "keywords": ["Blåbärssoppa"], "expected_source": ".dold.txt", "expected_loc": null, "via": "text"}
"#;

struct Env {
    tmp: tempfile::TempDir,
    config: Config,
    _rt: Option<tokio::runtime::Runtime>,
}

impl Env {
    fn new(svg: bool) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let mut config = Config {
            state_dir: tmp.path().join("state"),
            workers: 2,
            ..Config::default()
        };
        config.http.max_retries = 0;
        config.vlm.enabled = false;
        let rt = if svg {
            let rt = tokio::runtime::Runtime::new().unwrap();
            let listener = rt
                .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
                .unwrap();
            let addr = listener.local_addr().unwrap();
            rt.spawn(mock_openai::serve(listener, MockConfig::new(Mode::Svg)));
            config.svg.url = format!("http://{addr}/v1");
            Some(rt)
        } else {
            config.svg.enabled = false;
            None
        };
        fs::write(tmp.path().join("questions.jsonl"), QUESTIONS).unwrap();
        Self {
            tmp,
            config,
            _rt: rt,
        }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.tmp.path().join(rel)
    }

    fn opts(&self) -> EvaluateOptions {
        EvaluateOptions {
            src: fixtures().join("corpus").to_str().unwrap().to_owned(),
            dst: self.path("dst"),
            questions: Some(self.path("questions.jsonl")),
            report_dir: self.path("reports"),
            notes: vec!["Mock: inga kvalitetsmått.".to_owned()],
            ..EvaluateOptions::default()
        }
    }
}

fn services(config: &Config) -> Result<Services, String> {
    let mock = MockConverter::new().with_image(
        "mötesanteckningar/protokoll-styrgrupp.docx",
        fs::read(fixtures().join("images/pptx-org-chart.png")).unwrap(),
    );
    let images: Arc<dyn docmirror::images::ImageProcessor> = if config.svg.enabled {
        Arc::new(SvgProcessor::from_config(config).map_err(|e| e.to_string())?)
    } else {
        Arc::new(RasterProcessor)
    };
    Ok(Services {
        converters: ConverterRegistry::single(Arc::new(mock)),
        images,
    })
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .map(|rd| {
            rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

#[test]
fn fr21_evaluate_corpus_with_mock_svg() {
    let env = Env::new(true);
    let opts = env.opts();
    let eval = evaluate::run(&opts, &env.config, &services).unwrap();
    let report = &eval.report;
    assert_eq!(report.combos.len(), 1);
    let c = &report.combos[0];
    assert!(c.error.is_none(), "{:?}", c.error);
    assert_eq!(c.invariants, Ok(()));

    // Rapporten ligger utanför DST, med datum i namnet.
    let date = &report.generated_at[..10];
    assert_eq!(
        eval.report_path,
        env.path(&format!("reports/eval-{date}.md"))
    );
    let md = fs::read_to_string(&eval.report_path).unwrap();
    for needle in [
        "> **Obs:** Mock: inga kvalitetsmått.",
        "### Tid och genomströmning",
        "| png |",
        "### SVG",
        "#### Bildtext som `<text>` i SVG:n",
        "### Bilder sida vid sida",
        "Rätt källa och rätt läge: 2 av 5 (40 %)",
        "- **m1** (text, fel läge)",
        "- **m2** (table, fel källa)",
        "- **m3** (text, sökord saknas)",
        "## Iakttagelser (manuella)",
    ] {
        assert!(md.contains(needle), "missing {needle:?} in report:\n{md}");
    }

    // Tider per dokument: varje konverterad fil har ett resultat.
    let summary = c.summary.as_ref().unwrap();
    assert_eq!(summary.documents.len(), summary.converted);
    assert!(summary.documents.iter().all(|d| d.elapsed_secs >= 0.0));

    // Diagrammen blev SVG (organisationsschemat, TIFF-sidan, schemat i DOCX); fotot raster.
    let stats = c.analysis.class_stats();
    assert!(stats["diagram"].vector_ok >= 3, "{stats:?}");
    assert_eq!(stats["photo"].vector_ok, 0);
    assert!(c.analysis.svg_sizes().is_some());
    // Mockens SVG har ett <text>-element som inte motsvarar bildtexten.
    for v in &c.analysis.vectors {
        let o = v.overlap.as_ref().unwrap();
        assert_eq!(o.svg_text_elements, 1);
    }

    // Sida vid sida: original (avkodbart) och renderad PNG för varje vektorasset.
    let image_dir = env.path(&format!("reports/eval-{date}"));
    assert_eq!(c.images.len(), c.analysis.vectors.len());
    for img in &c.images {
        let orig = img
            .original
            .as_ref()
            .expect("original recorded during convert");
        let rendered = img.rendered.as_ref().unwrap();
        assert!(md.contains(&format!("![original]({orig})")));
        let png = fs::read(env.path("reports").join(rendered)).unwrap();
        let asset = &c
            .analysis
            .vectors
            .iter()
            .find(|v| v.asset.key == img.asset)
            .unwrap()
            .asset;
        let (w, h) = image::load_from_memory(&png)
            .unwrap()
            .to_rgba8()
            .dimensions();
        assert!(w <= asset.width && h <= asset.height && (w == asset.width || h == asset.height));
        image::load_from_memory(&fs::read(env.path("reports").join(orig)).unwrap()).unwrap();
    }
    assert_eq!(files_in(&image_dir).len(), 2 * c.images.len());

    // Träffandel och slutkod.
    assert_eq!(report.min_hit_rate(), Some(0.4));
    assert_eq!(evaluate_exit_code(report, None), 0);
    assert_eq!(evaluate_exit_code(report, Some(0.4)), 0);
    assert_eq!(evaluate_exit_code(report, Some(0.5)), 3);

    // --no-convert: samma DST analyseras, ny rapport med tid i namnet, originalet saknas.
    let opts2 = EvaluateOptions {
        no_convert: true,
        ..env.opts()
    };
    let eval2 = evaluate::run(
        &opts2,
        &env.config,
        &|_: &Config| -> Result<Services, String> {
            panic!("no services needed with --no-convert")
        },
    )
    .unwrap();
    assert_ne!(eval2.report_path, eval.report_path);
    let c2 = &eval2.report.combos[0];
    assert!(c2.summary.is_none());
    assert_eq!(c2.analysis.vectors.len(), c.analysis.vectors.len());
    assert!(
        c2.images
            .iter()
            .all(|i| i.original.is_none() && i.rendered.is_some())
    );
    assert_eq!(eval2.report.min_hit_rate(), Some(0.4));
    let md2 = fs::read_to_string(&eval2.report_path).unwrap();
    assert!(md2.contains("`--no-convert`"));
    assert!(md2.contains("tider saknas"));
}

#[test]
fn fr21_evaluate_several_combinations_use_subdirectories() {
    let env = Env::new(false);
    let opts = EvaluateOptions {
        models: vec![VlmModel::M500, VlmModel::B2],
        ..env.opts()
    };
    let eval = evaluate::run(&opts, &env.config, &services).unwrap();
    let labels: Vec<&str> = eval
        .report
        .combos
        .iter()
        .map(|c| c.combo.label.as_str())
        .collect();
    assert_eq!(labels, ["rs-500m", "rs-2b"]);
    for c in &eval.report.combos {
        assert_eq!(c.combo.dst, env.path("dst").join(&c.combo.label));
        assert_eq!(c.invariants, Ok(()));
        assert!(c.combo.dst.join("_index.jsonl").is_file());
        assert!(env.path("state/evaluate").join(&c.combo.label).is_dir());
        assert_eq!(c.questions.as_ref().unwrap().totals(), (2, 5));
        // Utan SVG: inga vektorassets, inga bilder.
        assert!(c.images.is_empty());
    }
    assert_eq!(files_in(&env.path("dst")), ["rs-2b", "rs-500m"]);
    let md = fs::read_to_string(&eval.report_path).unwrap();
    assert!(md.contains("## Kombination `rs-500m`") && md.contains("## Kombination `rs-2b`"));
}

#[test]
fn fr21_report_dir_must_be_outside_dst() {
    let env = Env::new(false);
    let opts = EvaluateOptions {
        report_dir: env.path("dst/reports"),
        ..env.opts()
    };
    let err = evaluate::run(&opts, &env.config, &services).unwrap_err();
    assert!(matches!(err, EvaluateError::Layout(_)), "{err}");
    // Inget skrevs i DST.
    assert!(files_in(&env.path("dst")).is_empty());
}
