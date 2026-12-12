//! Underkommandot `docmirror evaluate SRC DST` (FR-21, M6): kör korpusen och skriver en
//! rapport till `<state_dir>/reports/eval-<datum>.md` (utanför `DST`) med bilder i
//! katalogen `eval-<datum>/` bredvid.
//!
//! Gång:
//!
//! 1. För varje kombination av Docling-backend (`--backends rs,py`) och VLM-modell
//!    (`--models 500m,2b`) körs `convert` i processen ([`crate::pipeline::run_blocking`])
//!    till `DST`. Med fler än en kombination får varje kombination en egen
//!    underkatalog `<DST>/<backend>-<modell>/` och en egen journal
//!    `<state_dir>/evaluate/<backend>-<modell>/`; varje underkatalog är då ett eget
//!    `DST` som invarianterna gäller för (själva `<DST>` innehåller bara
//!    underkatalogerna). Bildflödet kapslas in ([`Recorder`]) så att originalrastret för
//!    varje vektorasset sparas för sida-vid-sida-bilderna (`DST` innehåller bara SVG:n).
//!    Med `--no-convert` analyseras bara befintligt `DST` och index.
//! 2. Mätvärden: tid per dokument ur [`crate::pipeline::Summary::documents`],
//!    statusfördelning, SVG-statistik och textjämförelse ([`metrics`]), sök- och
//!    spårbarhetstestet ([`questions`]), invarianterna ([`crate::invariants::check`]).
//! 3. Rapporten renderas ([`report`]) och skrivs atomiskt.
//!
//! Slutkod (i `cli`): 0 även när frågor missar eller filer misslyckas (det är en
//! rapport), 1 vid fatalt fel eller om en kombinations konvertering avbröts, 3 när
//! träffandelen understiger `--fail-under`.

pub mod metrics;
pub mod questions;
pub mod render;
pub mod report;

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use thiserror::Error;

use crate::config::{Config, DoclingBackend, VlmModel};
use crate::converters::BoxFuture;
use crate::images::{ImageContext, ImageError, ImageProcessor, ProcessedImage};
use crate::index::{AssetMode, Id, format_timestamp};
use crate::model::ImageData;
use crate::pipeline::{self, RunOptions, Services, Summary};
use metrics::DstAnalysis;
use questions::{MdCorpus, Question, QuestionResults};

/// Standardfil för frågor om `--questions` saknas (monteras t.ex. med
/// `-v ./tests/fixtures/questions.jsonl:/config/questions.jsonl:ro`).
pub const DEFAULT_QUESTIONS: &str = "/config/questions.jsonl";

/// Fel som avbryter utvärderingen.
#[derive(Debug, Error)]
pub enum EvaluateError {
    /// I/O-fel (rapportkatalog, `DST`).
    #[error("I/O error on {path}: {source}")]
    Io {
        /// Sökvägen.
        path: PathBuf,
        /// Underliggande fel.
        source: io::Error,
    },
    /// Frågefilen kunde inte läsas.
    #[error(transparent)]
    Questions(#[from] questions::QuestionError),
    /// Felaktig placering (rapporten i `DST` eller `SRC`, `DST` saknas).
    #[error("{0}")]
    Layout(String),
    /// Ogiltiga argument.
    #[error("{0}")]
    Invalid(String),
}

fn io_err(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> EvaluateError {
    let path = path.into();
    move |source| EvaluateError::Io { path, source }
}

/// Flaggor för utvärderingen.
#[derive(Debug, Clone, Default)]
pub struct EvaluateOptions {
    /// `SRC` (sökväg eller `file://`).
    pub src: String,
    /// `DST`.
    pub dst: PathBuf,
    /// Frågefil (JSONL); `None` hoppar över sök- och spårbarhetstestet.
    pub questions: Option<PathBuf>,
    /// Katalog för rapporten.
    pub report_dir: PathBuf,
    /// VLM-modeller; tomt = konfigurationens.
    pub models: Vec<VlmModel>,
    /// Docling-backends; tomt = konfigurationens.
    pub backends: Vec<DoclingBackend>,
    /// Konvertera inte; analysera bara befintligt `DST`.
    pub no_convert: bool,
    /// `--force` till `convert`.
    pub force: bool,
    /// `--force-svg` till `convert`.
    pub force_svg: bool,
    /// `--prune` till `convert`.
    pub prune: bool,
    /// Fria anteckningar i rapportens huvud (`--note`).
    pub notes: Vec<String>,
    /// Etikett i rapportens filnamn (`--report-label`): `eval-<datum>-<etikett>.md`.
    pub report_label: Option<String>,
}

/// En kombination av backend och modell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combination {
    /// Docling-backend.
    pub backend: DoclingBackend,
    /// VLM-modell.
    pub model: VlmModel,
    /// `<backend>-<modell>`, t.ex. `rs-500m`.
    pub label: String,
    /// `DST` för kombinationen.
    pub dst: PathBuf,
    /// `state_dir` för kombinationen.
    pub state_dir: PathBuf,
}

/// Backendens namn i konfiguration och CLI.
pub fn backend_name(b: DoclingBackend) -> &'static str {
    match b {
        DoclingBackend::Rs => "rs",
        DoclingBackend::Py => "py",
    }
}

/// Kombinationerna (backend yttre, modell inre). En enda kombination använder `DST`
/// och `state_dir` som de är; flera får underkataloger.
pub fn combinations(opts: &EvaluateOptions, config: &Config) -> Vec<Combination> {
    let backends = if opts.backends.is_empty() {
        vec![config.docling.backend]
    } else {
        dedup(&opts.backends)
    };
    let models = if opts.models.is_empty() {
        vec![config.vlm.model]
    } else {
        dedup(&opts.models)
    };
    let multi = backends.len() * models.len() > 1;
    let mut out = Vec::new();
    for b in &backends {
        for m in &models {
            let label = format!("{}-{}", backend_name(*b), m.as_str());
            let (dst, state_dir) = if multi {
                (
                    opts.dst.join(&label),
                    config.state_dir.join("evaluate").join(&label),
                )
            } else {
                (opts.dst.clone(), config.state_dir.clone())
            };
            out.push(Combination {
                backend: *b,
                model: *m,
                label,
                dst,
                state_dir,
            });
        }
    }
    out
}

fn dedup<T: PartialEq + Copy>(v: &[T]) -> Vec<T> {
    let mut out = Vec::new();
    for x in v {
        if !out.contains(x) {
            out.push(*x);
        }
    }
    out
}

/// Bildflöde som delegerar till ett annat och sparar originalbyten för varje bild som
/// blev ett vektorasset (för sida-vid-sida-bilderna).
pub struct Recorder {
    inner: Arc<dyn ImageProcessor>,
    originals: Mutex<BTreeMap<Id, Vec<u8>>>,
}

impl Recorder {
    /// Kapslar in `inner`.
    pub fn new(inner: Arc<dyn ImageProcessor>) -> Self {
        Self {
            inner,
            originals: Mutex::new(BTreeMap::new()),
        }
    }

    /// Originalbyten per vektorasset-id.
    pub fn originals(&self) -> BTreeMap<Id, Vec<u8>> {
        self.originals.lock().map(|m| m.clone()).unwrap_or_default()
    }
}

impl ImageProcessor for Recorder {
    fn process<'a>(
        &'a self,
        img: &'a ImageData,
        ctx: &'a ImageContext<'a>,
    ) -> BoxFuture<'a, Result<ProcessedImage, ImageError>> {
        Box::pin(async move {
            let out = self.inner.process(img, ctx).await?;
            if let Some(a) = &out.asset
                && a.mode == AssetMode::Vector
                && let Ok(mut m) = self.originals.lock()
            {
                m.entry(a.key).or_insert_with(|| img.bytes.clone());
            }
            Ok(out)
        })
    }

    fn preflight(&self) -> BoxFuture<'_, Result<(), String>> {
        self.inner.preflight()
    }
}

/// En sida-vid-sida-bild i rapporten (sökvägar relativt rapportkatalogen).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideBySide {
    /// Assetets id.
    pub asset: Id,
    /// Originalrastret.
    pub original: Option<String>,
    /// SVG:n renderad till PNG.
    pub rendered: Option<String>,
    /// Anmärkningar (saknat original, renderingsfel).
    pub notes: Vec<String>,
}

/// Resultatet för en kombination.
#[derive(Debug, Clone)]
pub struct CombinationResult {
    /// Kombinationen.
    pub combo: Combination,
    /// VLM påslagen.
    pub vlm_enabled: bool,
    /// SVG påslagen.
    pub svg_enabled: bool,
    /// Sammanfattningen av `convert` (saknas med `--no-convert` eller vid fel).
    pub summary: Option<Summary>,
    /// Fatalt fel i `convert` (rapporten skrivs ändå).
    pub error: Option<String>,
    /// Analysen av `DST`.
    pub analysis: DstAnalysis,
    /// Sök- och spårbarhetstestet.
    pub questions: Option<QuestionResults>,
    /// Sökord med å/ä/ö: (fråga, sökord, finns ordagrant i förväntad källa).
    pub swedish_keywords: Vec<(String, String, bool)>,
    /// Invarianterna (`Err` med brotten).
    pub invariants: Result<(), Vec<String>>,
    /// Sida-vid-sida-bilder.
    pub images: Vec<SideBySide>,
}

/// Hela rapporten.
#[derive(Debug, Clone)]
pub struct Report {
    /// När rapporten skrevs (RFC 3339, UTC).
    pub generated_at: String,
    /// `SRC`.
    pub src: String,
    /// `DST`.
    pub dst: PathBuf,
    /// Frågefilen.
    pub questions_file: Option<PathBuf>,
    /// Katalogen för bilder, relativt rapportkatalogen (`eval-<datum>`).
    pub image_dir: String,
    /// Bara analys (`--no-convert`).
    pub no_convert: bool,
    /// Flaggor till `convert` (för huvudet).
    pub convert_flags: Vec<&'static str>,
    /// Anteckningar (`--note`).
    pub notes: Vec<String>,
    /// Antal typsnitt för `resvg`.
    pub fonts: usize,
    /// En post per kombination.
    pub combos: Vec<CombinationResult>,
}

impl Report {
    /// Lägsta träffandel över kombinationerna (`None` utan frågor).
    pub fn min_hit_rate(&self) -> Option<f64> {
        self.combos
            .iter()
            .filter_map(|c| c.questions.as_ref().map(QuestionResults::hit_rate))
            .reduce(f64::min)
    }

    /// Sant om någon kombinations konvertering avbröts.
    pub fn has_errors(&self) -> bool {
        self.combos.iter().any(|c| c.error.is_some())
    }
}

/// Resultatet av [`run`].
#[derive(Debug, Clone)]
pub struct Evaluation {
    /// Rapportfilen.
    pub report_path: PathBuf,
    /// Rapporten.
    pub report: Report,
}

/// Filnamnsstammen: `eval-<YYYY-MM-DD>` (med etikett `eval-<YYYY-MM-DD>-<etikett>`),
/// eller samma stam följd av `-<HHMMSS>` om den redan finns i `dir`.
pub fn report_stem(dir: &Path, timestamp: &str, label: Option<&str>) -> String {
    let date = timestamp.get(..10).unwrap_or(timestamp);
    let stem = match label {
        Some(l) => format!("eval-{date}-{l}"),
        None => format!("eval-{date}"),
    };
    if !dir.join(format!("{stem}.md")).exists() && !dir.join(&stem).exists() {
        return stem;
    }
    let time: String = timestamp
        .get(11..19)
        .unwrap_or("")
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    format!("{stem}-{time}")
}

/// Kanonisk sökväg även för en sökväg som inte finns ännu (närmaste befintliga förälder
/// kanoniseras, resten läggs till).
fn canon(p: &Path) -> PathBuf {
    if let Ok(c) = fs::canonicalize(p) {
        return c;
    }
    match (p.parent(), p.file_name()) {
        (Some(parent), Some(name)) if !parent.as_os_str().is_empty() => canon(parent).join(name),
        _ => p.to_path_buf(),
    }
}

/// Kör utvärderingen och skriver rapporten. `make_services` bygger konverterare och
/// bildflöde för en kombinations konfiguration (i `cli`: [`crate::cli::default_services`]).
pub fn run(
    opts: &EvaluateOptions,
    config: &Config,
    make_services: &dyn Fn(&Config) -> Result<Services, String>,
) -> Result<Evaluation, EvaluateError> {
    let questions: Option<Vec<Question>> = match &opts.questions {
        Some(p) => Some(questions::load(p)?),
        None => None,
    };
    let src = crate::paths::parse_source_root(&opts.src)
        .map_err(|e| EvaluateError::Invalid(e.to_string()))?;
    if opts.no_convert && !opts.dst.is_dir() {
        return Err(EvaluateError::Layout(format!(
            "target {} does not exist (--no-convert analyses an existing DST)",
            opts.dst.display()
        )));
    }
    if !opts.no_convert {
        fs::create_dir_all(&opts.dst).map_err(io_err(&opts.dst))?;
    }
    let report_c = canon(&opts.report_dir);
    if report_c.starts_with(canon(&opts.dst)) {
        return Err(EvaluateError::Layout(format!(
            "report directory {} must not be inside the target {}",
            opts.report_dir.display(),
            opts.dst.display()
        )));
    }
    if report_c.starts_with(canon(&src)) {
        return Err(EvaluateError::Layout(format!(
            "report directory {} must not be inside the source tree {}",
            opts.report_dir.display(),
            src.display()
        )));
    }
    fs::create_dir_all(&opts.report_dir).map_err(io_err(&opts.report_dir))?;

    let generated_at = format_timestamp(SystemTime::now());
    let stem = report_stem(
        &opts.report_dir,
        &generated_at,
        opts.report_label.as_deref(),
    );
    let image_dir = opts.report_dir.join(&stem);
    let fonts = render::Fonts::system();
    let combos = combinations(opts, config);
    let multi = combos.len() > 1;

    let mut results = Vec::new();
    for combo in combos {
        tracing::info!(combination = combo.label, dst = %combo.dst.display(), "evaluate: combination");
        let mut cfg = config.clone();
        cfg.docling.backend = combo.backend;
        cfg.vlm.model = combo.model;
        cfg.state_dir = combo.state_dir.clone();

        let mut summary = None;
        let mut error = None;
        let mut originals = BTreeMap::new();
        if !opts.no_convert {
            match make_services(&cfg) {
                Ok(services) => {
                    let recorder = Arc::new(Recorder::new(services.images.clone()));
                    let services = Services {
                        converters: services.converters,
                        images: recorder.clone(),
                    };
                    let run_opts = RunOptions {
                        src: opts.src.clone(),
                        dst: combo.dst.clone(),
                        dry_run: false,
                        force: opts.force,
                        force_svg: opts.force_svg,
                        prune: opts.prune,
                        discard_journal: false,
                        ..RunOptions::default()
                    };
                    match pipeline::run_blocking(&run_opts, &cfg, &services) {
                        Ok(s) => summary = Some(s),
                        Err(e) => {
                            tracing::error!(combination = combo.label, error = %e, "evaluate: convert failed");
                            error = Some(e.to_string());
                        }
                    }
                    originals = recorder.originals();
                }
                Err(e) => error = Some(e),
            }
        }

        let analysis = if combo.dst.join(crate::paths::INDEX_FILE).is_file() {
            DstAnalysis::load(&combo.dst).unwrap_or_else(|e| {
                error.get_or_insert(format!("cannot read index: {e}"));
                DstAnalysis::default()
            })
        } else {
            DstAnalysis::default()
        };
        let corpus = if combo.dst.is_dir() {
            MdCorpus::load(&combo.dst)?
        } else {
            MdCorpus::default()
        };
        let qres = questions
            .as_ref()
            .map(|qs| questions::evaluate_corpus(&corpus, qs));
        let swedish_keywords = questions
            .as_deref()
            .map(|qs| swedish_keywords(&corpus, qs))
            .unwrap_or_default();
        let invariants = if combo.dst.is_dir() {
            crate::invariants::check(&combo.dst)
        } else {
            Err(vec![format!("{} does not exist", combo.dst.display())])
        };
        let prefix = if multi {
            format!("{}-", combo.label)
        } else {
            String::new()
        };
        let images = side_by_side(
            &analysis, &combo.dst, &originals, &image_dir, &stem, &prefix, &fonts,
        )?;
        results.push(CombinationResult {
            vlm_enabled: cfg.vlm.enabled,
            svg_enabled: cfg.svg.enabled,
            combo,
            summary,
            error,
            analysis,
            questions: qres,
            swedish_keywords,
            invariants,
            images,
        });
    }

    let mut convert_flags = Vec::new();
    for (on, flag) in [
        (opts.force, "--force"),
        (opts.force_svg, "--force-svg"),
        (opts.prune, "--prune"),
    ] {
        if on {
            convert_flags.push(flag);
        }
    }
    let report = Report {
        generated_at,
        src: opts.src.clone(),
        dst: opts.dst.clone(),
        questions_file: opts.questions.clone(),
        image_dir: stem.clone(),
        no_convert: opts.no_convert,
        convert_flags,
        notes: opts.notes.clone(),
        fonts: fonts.len(),
        combos: results,
    };
    let report_path = opts.report_dir.join(format!("{stem}.md"));
    crate::fsio::write_atomic(&report_path, report::render(&report).as_bytes())
        .map_err(io_err(&report_path))?;
    tracing::info!(report = %report_path.display(), "evaluate: report written");
    Ok(Evaluation {
        report_path,
        report,
    })
}

/// Sökord med å/ä/ö och om de står ordagrant (skiftlägeskänsligt) i förväntad källas
/// `.md`.
fn swedish_keywords(corpus: &MdCorpus, qs: &[Question]) -> Vec<(String, String, bool)> {
    use unicode_normalization::UnicodeNormalization;
    let mut out = Vec::new();
    for q in qs {
        let expected: String = q.expected_source.nfc().collect();
        let file = corpus.files.iter().find(|f| {
            f.source_path
                .as_deref()
                .map(|s| s.nfc().collect::<String>())
                == Some(expected.clone())
        });
        for k in &q.keywords {
            if !k.chars().any(|c| "åäöÅÄÖ".contains(c)) {
                continue;
            }
            let found =
                file.is_some_and(|f| f.lines.iter().any(|(_, l, _)| l.contains(k.as_str())));
            out.push((q.id.clone(), k.clone(), found));
        }
    }
    out
}

/// Skriver originalraster och renderad SVG för varje vektorasset till `image_dir`.
fn side_by_side(
    analysis: &DstAnalysis,
    dst: &Path,
    originals: &BTreeMap<Id, Vec<u8>>,
    image_dir: &Path,
    stem: &str,
    prefix: &str,
    fonts: &render::Fonts,
) -> Result<Vec<SideBySide>, EvaluateError> {
    let mut out = Vec::new();
    for v in &analysis.vectors {
        let a = &v.asset;
        fs::create_dir_all(image_dir).map_err(io_err(image_dir))?;
        let mut item = SideBySide {
            asset: a.key,
            original: None,
            rendered: None,
            notes: Vec::new(),
        };
        match originals.get(&a.key).map(|b| render::displayable(b)) {
            Some(Ok((bytes, ext))) => {
                let name = format!("{prefix}{}-original.{ext}", a.key);
                let path = image_dir.join(&name);
                fs::write(&path, bytes).map_err(io_err(&path))?;
                item.original = Some(format!("{stem}/{name}"));
            }
            Some(Err(e)) => item
                .notes
                .push(format!("originalet kunde inte sparas: {e}")),
            None => item.notes.push(
                "originalrastret finns inte i DST (bara när evaluate konverterar)".to_owned(),
            ),
        }
        let fit = (a.width > 0 && a.height > 0).then_some((a.width, a.height));
        match fs::read(dst.join(&a.path))
            .map_err(|e| e.to_string())
            .and_then(|svg| render::svg_to_png(&svg, fit, fonts))
        {
            Ok(png) => {
                let name = format!("{prefix}{}-svg.png", a.key);
                let path = image_dir.join(&name);
                fs::write(&path, png).map_err(io_err(&path))?;
                item.rendered = Some(format!("{stem}/{name}"));
            }
            Err(e) => item.notes.push(format!("SVG:n kunde inte renderas: {e}")),
        }
        out.push(item);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr21_combinations_use_subdirectories_only_when_several() {
        let config = Config::default();
        let mut opts = EvaluateOptions {
            dst: PathBuf::from("/dst"),
            ..EvaluateOptions::default()
        };
        let one = combinations(&opts, &config);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].label, "rs-500m");
        assert_eq!(one[0].dst, PathBuf::from("/dst"));
        assert_eq!(one[0].state_dir, PathBuf::from("/state"));
        opts.models = vec![VlmModel::M500, VlmModel::B2, VlmModel::M500];
        opts.backends = vec![DoclingBackend::Rs, DoclingBackend::Py];
        let many = combinations(&opts, &config);
        let labels: Vec<&str> = many.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["rs-500m", "rs-2b", "py-500m", "py-2b"]);
        assert_eq!(many[3].dst, PathBuf::from("/dst/py-2b"));
        assert_eq!(many[3].state_dir, PathBuf::from("/state/evaluate/py-2b"));
    }

    #[test]
    fn fr21_report_stem_gets_time_when_taken() {
        let tmp = tempfile::tempdir().unwrap();
        let ts = "2026-12-10T14:03:22Z";
        assert_eq!(report_stem(tmp.path(), ts, None), "eval-2026-12-10");
        fs::write(tmp.path().join("eval-2026-12-10.md"), "x").unwrap();
        assert_eq!(report_stem(tmp.path(), ts, None), "eval-2026-12-10-140322");
        // Etikett (--report-label): egen stam, samma regel vid krock.
        assert_eq!(
            report_stem(tmp.path(), ts, Some("cpu")),
            "eval-2026-12-10-cpu"
        );
        fs::create_dir(tmp.path().join("eval-2026-12-10-cpu")).unwrap();
        assert_eq!(
            report_stem(tmp.path(), ts, Some("cpu")),
            "eval-2026-12-10-cpu-140322"
        );
    }
}
