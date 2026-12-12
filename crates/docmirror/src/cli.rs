//! Kommandoradsgränssnittet (`clap`) och körning av underkommandona.
//!
//! Underkommandon:
//!
//! - `convert SRC DST`: speglar källträdet till målträdet ([`crate::pipeline`]). Slutkod
//!   0 utan fel, 2 om någon fil misslyckades, 130 om SIGTERM/SIGINT avbröt körningen
//!   (efter kontrollpunkt), 1 vid fel som avbröt körningen.
//!   Med `--sleep-after` söves `granite-vlm` och `svg-worker` efteråt (WP11.2,
//!   [`crate::clients::gate`]).
//! - `evaluate SRC DST`: kör `convert` per kombination av backend och modell, mäter och
//!   skriver en rapport till `<state_dir>/reports/` ([`crate::evaluate`]). Slutkod 0 även
//!   när frågor missar, 1 vid fatalt fel, 3 under `--fail-under`.
//! - `check DST`: kontrollerar `DST`-invarianterna ([`crate::invariants::check`]) och
//!   skriver brotten; slutkod 0 utan brott, 1 med brott. För drift och release-kontrollen
//!   (avbilden saknar skal, så kontrollen måste vara ett underkommando).
//! - `watch SRC DST`: långlivad bevakning ([`crate::watch`], WP11): samma inkrementella
//!   pass som `convert` vid polltidur, filhändelser och daglig full avstämning. Slutkod 0
//!   efter SIGTERM/SIGINT mellan passen, 130 om ett pass avbröts (kontrollpunkt skrivs),
//!   1 vid fel i `DST`, index eller journal.
//! - `healthcheck`: läser och validerar konfigurationen och avslutar med kod 0 om den är
//!   giltig, annars 1. Med `--watch` dessutom statusfilen från `watch` (saknad eller
//!   inaktuell ger 1). Används som `healthcheck` i `compose.yaml`, eftersom
//!   `FROM scratch`-avbilden saknar skal och curl.
//!
//! Flaggor som kan sättas via miljövariabler har prefixet `DOCMIRROR_`.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Args, Parser, Subcommand, ValueEnum};
use thiserror::Error;

use crate::clients::docling::mapper::MapOptions;
use crate::clients::docling::{DoclingClient, DoclingConverter, VlmCheck};
use crate::clients::gate::{self, ModelGate};
use crate::config::{
    Config, ConfigSource, DoclingBackend, EventsMode, GateBackend, Overrides, Secret, VlmModel,
};
use crate::converters::{Converter, ConverterRegistry, UnsupportedConverter};
use crate::evaluate::{self, EvaluateOptions};
use crate::images::vector::SvgProcessor;
use crate::model::Route;
use crate::pipeline::{self, RunOptions, Services};

/// Konverterare och bildflöde för `convert`: Docling (backend enligt `docling.backend`)
/// för native-vägen och, om VLM är påslagen, samma klient med `pipeline=vlm` för
/// VLM-vägen. Med `--no-vlm` är VLM-vägen en [`UnsupportedConverter`] (routern väljer
/// den då aldrig). Med VLM påslagen kontrollerar VLM-konverterarens `preflight` att
/// `granite-vlm` (`vlm.url`) serverar modellen för `--model` ([`VlmCheck`]). Bildflödet är
/// [`SvgProcessor`]: klassificering och, med SVG påslagen, `svg-worker` (vars `preflight`
/// kontrollerar `svg.model`).
pub fn default_services(config: &Config) -> anyhow::Result<Services> {
    services_and_gates(config).map(|(services, _)| services)
}

/// Som [`default_services`], och dessutom gates för väckning och sömn av modelltjänsterna
/// (WP11.2; tom om `vlm.gate` och `svg.gate` har backend `none`). Gaterna delas med
/// konverteraren och bildflödet, så att `convert --sleep-after` kan söva efteråt.
pub fn services_and_gates(config: &Config) -> anyhow::Result<(Services, Vec<Arc<ModelGate>>)> {
    let vlm_gate = ModelGate::vlm(config)?;
    let svg_gate = ModelGate::svg(config)?;
    let gates: Vec<Arc<ModelGate>> = vlm_gate.iter().chain(svg_gate.iter()).cloned().collect();
    let client = Arc::new(DoclingClient::from_config(config)?);
    let map = MapOptions {
        skip_page_furniture: config.docling.skip_page_furniture,
    };
    let native: Arc<dyn Converter> =
        Arc::new(DoclingConverter::new(client.clone(), Route::Native, map));
    let vlm: Arc<dyn Converter> = if config.vlm.enabled {
        Arc::new(
            DoclingConverter::new(client, Route::Vlm, map)
                .with_vlm_check(VlmCheck::from_config(config)?)
                .with_gate(vlm_gate),
        )
    } else {
        Arc::new(UnsupportedConverter::with_reason(
            "VLM-vägen är avstängd (--no-vlm)",
        ))
    };
    let services = Services {
        converters: ConverterRegistry {
            native,
            vlm,
            unsupported: Arc::new(UnsupportedConverter::new()),
        },
        images: Arc::new(SvgProcessor::from_config(config)?.with_gate(svg_gate)),
    };
    Ok((services, gates))
}

/// Fel som hör till CLI-lagret.
#[derive(Debug, Error)]
pub enum CliError {
    /// `--force-svg` begärdes men vektorisering är avstängd.
    #[error(
        "--force-svg cannot be combined with disabled SVG (--no-svg, DOCMIRROR_NO_SVG or svg.enabled = false)"
    )]
    ForceSvgWithoutSvg,
}

/// Loggformat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum LogFormat {
    /// Strukturerade JSON-rader (standard).
    Json,
    /// Läsbar text.
    Text,
}

/// `docmirror`: speglar ett källträd till sökbar Markdown med SVG-bilder.
#[derive(Debug, Parser)]
#[command(name = "docmirror", version, about, long_about = None)]
pub struct Cli {
    /// Konfigurationsfil (TOML). Utan flagga läses /config/config.toml om den finns.
    #[arg(long, global = true, env = "DOCMIRROR_CONFIG", value_name = "PATH")]
    pub config: Option<PathBuf>,

    /// Loggformat på stdout.
    #[arg(long, global = true, value_enum, default_value_t = LogFormat::Json, env = "DOCMIRROR_LOG_FORMAT")]
    pub log_format: LogFormat,

    /// Lägsta loggnivå (error, warn, info, debug, trace).
    #[arg(
        long,
        global = true,
        default_value = "info",
        env = "DOCMIRROR_LOG_LEVEL"
    )]
    pub log_level: tracing::Level,

    /// Underkommando.
    #[command(subcommand)]
    pub command: Command,
}

/// Underkommandon.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Spegla SRC till DST (Markdown + _assets/ + _index.jsonl).
    Convert(ConvertArgs),
    /// Kör utvärderingen och skriv rapport till /state/reports/.
    Evaluate(EvaluateArgs),
    /// Kontrollera DST-invarianterna (kod 0 = inga brott, 1 = brott).
    Check(CheckArgs),
    /// Bevaka SRC och spegla ändringar till DST löpande (polling + inotify).
    Watch(WatchArgs),
    /// Kontrollera att konfigurationen går att läsa och är giltig (kod 0 = frisk).
    Healthcheck(HealthcheckArgs),
}

/// Flaggor som överstyr konfigurationen; delas av `convert` och `evaluate`.
#[derive(Debug, Clone, Default, Args)]
pub struct OverrideArgs {
    /// Granite Docling V2-modell för VLM-vägen; ska stämma med GRANITE_MODEL i granite-vlm.
    #[arg(long, value_enum, env = "DOCMIRROR_VLM_MODEL")]
    pub model: Option<VlmModel>,

    /// Vektorisera inte; alla bilder skrivs som originalraster.
    #[arg(long, env = "DOCMIRROR_NO_SVG")]
    pub no_svg: bool,

    /// Använd inte VLM-vägen (bara native/OCR).
    #[arg(long, env = "DOCMIRROR_NO_VLM")]
    pub no_vlm: bool,

    /// Parallellism för crawl och I/O.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u16).range(1..))]
    pub workers: Option<u16>,

    /// Ta med dolda filer och kataloger.
    #[arg(long)]
    pub include_hidden: bool,

    /// Bas för source_url (file://, \\UNC\ eller https://).
    #[arg(long, env = "DOCMIRROR_SOURCE_URL_BASE", value_name = "URL")]
    pub source_url_base: Option<String>,

    /// Docling-backend.
    #[arg(long, value_enum, env = "DOCMIRROR_DOCLING_BACKEND")]
    pub docling_backend: Option<DoclingBackend>,

    /// Bas-URL till Granite-tjänsten (vlm.url), t.ex. en fjärrmotor. API-nyckeln sätts
    /// bara med miljövariabeln DOCMIRROR_VLM_API_KEY.
    #[arg(long, env = "DOCMIRROR_VLM_URL", value_name = "URL")]
    pub vlm_url: Option<String>,

    /// Bas-URL till SVG-tjänsten (svg.url). API-nyckeln sätts bara med
    /// DOCMIRROR_SVG_API_KEY.
    #[arg(long, env = "DOCMIRROR_SVG_URL", value_name = "URL")]
    pub svg_url: Option<String>,

    /// Tidsgräns per SVG-anrop i sekunder (svg.timeout_secs; på CPU 3600–7200).
    #[arg(long, env = "DOCMIRROR_SVG_TIMEOUT_SECS", value_name = "SECS",
          value_parser = clap::value_parser!(u64).range(1..))]
    pub svg_timeout_secs: Option<u64>,

    /// Väckning och sömn av granite-vlm och svg-worker: none (standard) eller vllm-sleep
    /// (vLLM:s sömnläge, bara GPU; vlm.gate.backend och svg.gate.backend).
    #[arg(long, value_enum, env = "DOCMIRROR_MODEL_GATE")]
    pub model_gate: Option<GateBackend>,
}

/// Miljövariablerna med API-nycklar. De läses bara ur miljön (en flagga syns i `ps`).
pub const VLM_API_KEY_ENV: &str = "DOCMIRROR_VLM_API_KEY";
/// Se [`VLM_API_KEY_ENV`].
pub const SVG_API_KEY_ENV: &str = "DOCMIRROR_SVG_API_KEY";

impl OverrideArgs {
    /// Översätter flaggorna och API-nycklarna i processens miljö till [`Overrides`].
    pub fn to_overrides(&self) -> Overrides {
        self.to_overrides_with(|name| std::env::var(name).ok())
    }

    /// Som [`OverrideArgs::to_overrides`] med en egen miljö (tester).
    pub fn to_overrides_with(&self, env: impl Fn(&str) -> Option<String>) -> Overrides {
        Overrides {
            source_url_base: self.source_url_base.clone(),
            include_hidden: self.include_hidden,
            workers: self.workers.map(usize::from),
            model: self.model,
            no_svg: self.no_svg,
            no_vlm: self.no_vlm,
            docling_backend: self.docling_backend,
            vlm_url: self.vlm_url.clone(),
            svg_url: self.svg_url.clone(),
            svg_timeout_secs: self.svg_timeout_secs,
            vlm_api_key: env(VLM_API_KEY_ENV).and_then(Secret::new),
            svg_api_key: env(SVG_API_KEY_ENV).and_then(Secret::new),
            model_gate: self.model_gate,
        }
    }
}

/// Argument till `convert`.
#[derive(Debug, Clone, Args)]
pub struct ConvertArgs {
    /// Källträd: sökväg eller file://-URL inom en monterad volym (t.ex. /src).
    pub src: String,

    /// Målträd (t.ex. /dst).
    pub dst: PathBuf,

    /// Visa vad som skulle göras utan att skriva något.
    #[arg(long)]
    pub dry_run: bool,

    /// Konvertera och skriv om alla .md-filer även om källan är oförändrad.
    #[arg(long)]
    pub force: bool,

    /// Generera om alla SVG:er även om svg_params är oförändrade.
    // Kontrolleras mot den slutliga konfigurationen i `run`, inte med `conflicts_with`,
    // eftersom clap räknar `DOCMIRROR_NO_SVG=false` som angiven.
    #[arg(long)]
    pub force_svg: bool,

    /// Ta bort .md, indexposter och assets för källfiler som inte längre finns.
    #[arg(long)]
    pub prune: bool,

    /// Kasta en journal i state_dir som hör till ett annat DST i stället för att
    /// avbryta (en state-volym per DST; se README).
    #[arg(long)]
    pub discard_journal: bool,

    /// Söv granite-vlm och svg-worker när körningen är klar (kräver --model-gate
    /// vllm-sleep eller backend i [vlm.gate]/[svg.gate]).
    #[arg(long)]
    pub sleep_after: bool,

    /// Överstyrningar av konfigurationen.
    #[command(flatten)]
    pub overrides: OverrideArgs,
}

/// Argument till `watch`.
#[derive(Debug, Clone, Args)]
pub struct WatchArgs {
    /// Källträd: sökväg eller file://-URL (t.ex. /src).
    pub src: String,

    /// Målträd (t.ex. /dst).
    pub dst: PathBuf,

    /// Sekunder mellan passen när inget händer (watch.poll_interval_secs).
    #[arg(long, value_name = "SECS", value_parser = clap::value_parser!(u64).range(1..))]
    pub poll_interval: Option<u64>,

    /// Filer yngre än så här (sekunder) väntar till ett senare pass (watch.settle_secs).
    #[arg(long, value_name = "SECS")]
    pub settle: Option<u64>,

    /// Filhändelser med inotify: auto, on eller off (watch.events).
    #[arg(long, value_enum, env = "DOCMIRROR_WATCH_EVENTS")]
    pub events: Option<EventsMode>,

    /// Ta inte bort utdata för källor som försvunnit (watch.prune = false).
    #[arg(long)]
    pub no_prune: bool,

    /// Kasta en journal i state_dir som hör till ett annat DST (första passet).
    #[arg(long)]
    pub discard_journal: bool,

    /// Överstyrningar av konfigurationen.
    #[command(flatten)]
    pub overrides: OverrideArgs,
}

impl WatchArgs {
    /// Lägger flaggorna på `[watch]`.
    pub fn apply(&self, config: &mut Config) {
        if let Some(s) = self.poll_interval {
            config.watch.poll_interval_secs = s;
        }
        if let Some(s) = self.settle {
            config.watch.settle_secs = s;
        }
        if let Some(e) = self.events {
            config.watch.events = e;
        }
        if self.no_prune {
            config.watch.prune = false;
        }
    }
}

/// Argument till `healthcheck`.
#[derive(Debug, Clone, Default, Args)]
pub struct HealthcheckArgs {
    /// Kontrollera även statusfilen från `docmirror watch` (watch.status_file): saknad
    /// fil eller ett hjärtslag äldre än stale_after_secs ger kod 1.
    #[arg(long)]
    pub watch: bool,
}

/// Argument till `check`.
#[derive(Debug, Clone, Args)]
pub struct CheckArgs {
    /// Målträd att kontrollera (t.ex. /dst).
    pub dst: PathBuf,
}

/// Argument till `evaluate`.
#[derive(Debug, Clone, Args)]
pub struct EvaluateArgs {
    /// Korpus att konvertera: sökväg eller file://-URL (t.ex. /src).
    pub src: String,

    /// Målträd för utvärderingskörningen (t.ex. /dst). Med flera kombinationer får varje
    /// kombination en underkatalog <DST>/<backend>-<modell>/.
    pub dst: PathBuf,

    /// Frågor för sök- och spårbarhetstestet (JSONL). Standard: /config/questions.jsonl
    /// om den finns, annars hoppas testet över.
    #[arg(long, value_name = "PATH")]
    pub questions: Option<PathBuf>,

    /// Katalog för rapporten (standard: <state_dir>/reports). Får inte ligga i DST eller SRC.
    #[arg(long, value_name = "PATH")]
    pub report_dir: Option<PathBuf>,

    /// VLM-modeller att jämföra, kommaseparerat (standard: konfigurationens).
    #[arg(long, value_enum, value_delimiter = ',', value_name = "MODELS")]
    pub models: Vec<VlmModel>,

    /// Docling-backends att jämföra, kommaseparerat (standard: konfigurationens).
    #[arg(long, value_enum, value_delimiter = ',', value_name = "BACKENDS")]
    pub backends: Vec<DoclingBackend>,

    /// Konvertera inte; analysera bara befintligt DST och index.
    #[arg(long)]
    pub no_convert: bool,

    /// Konvertera och skriv om alla .md-filer (ger tider för alla filer).
    #[arg(long, conflicts_with = "no_convert")]
    pub force: bool,

    /// Generera om alla SVG:er.
    #[arg(long, conflicts_with = "no_convert")]
    pub force_svg: bool,

    /// Ta bort utdata för källfiler som inte längre finns.
    #[arg(long, conflicts_with = "no_convert")]
    pub prune: bool,

    /// Anteckning i rapportens huvud (kan anges flera gånger).
    #[arg(long, value_name = "TEXT")]
    pub note: Vec<String>,

    /// Etikett i rapportens filnamn: eval-<datum>-<etikett>.md (bokstäver, siffror, . _ -).
    #[arg(long, value_name = "LABEL", value_parser = parse_label)]
    pub report_label: Option<String>,

    /// Avsluta med kod 3 om andelen frågor med rätt källa och läge är under värdet (0–1).
    #[arg(long, value_name = "RATIO", value_parser = parse_ratio)]
    pub fail_under: Option<f64>,

    /// Överstyrningar av konfigurationen.
    #[command(flatten)]
    pub overrides: OverrideArgs,
}

/// Tolkar en etikett för rapportens filnamn: 1–40 tecken ur `A-Za-z0-9._-`, inte
/// inledande punkt.
fn parse_label(s: &str) -> Result<String, String> {
    let ok = !s.is_empty()
        && s.len() <= 40
        && !s.starts_with('.')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if ok {
        Ok(s.to_owned())
    } else {
        Err(format!(
            "invalid label {s:?}: use 1-40 characters from A-Z a-z 0-9 . _ -"
        ))
    }
}

/// Kör `check DST`: slutkod (0 utan brott, 1 med brott) och resultatet som JSON
/// (`{"check":{"dst":…,"ok":…,"violations":[…]}}`).
pub fn check_dst(dst: &std::path::Path) -> (u8, serde_json::Value) {
    let violations = match crate::invariants::check(dst) {
        Ok(()) => Vec::new(),
        Err(v) => v,
    };
    let code = u8::from(!violations.is_empty());
    let value = serde_json::json!({ "check": {
        "dst": dst,
        "ok": violations.is_empty(),
        "violations": violations,
    }});
    (code, value)
}

/// Tolkar en andel mellan 0 och 1.
fn parse_ratio(s: &str) -> Result<f64, String> {
    let v: f64 = s.parse().map_err(|e| format!("{e}"))?;
    if (0.0..=1.0).contains(&v) {
        Ok(v)
    } else {
        Err(format!("must be between 0 and 1, got {v}"))
    }
}

/// Läser konfigurationen och lägger på överstyrningar.
fn load_config(path: Option<&std::path::Path>, overrides: &Overrides) -> anyhow::Result<Config> {
    let (mut config, source) = Config::load(path)?;
    match &source {
        ConfigSource::File(p) => tracing::debug!(path = %p.display(), "config loaded"),
        ConfigSource::Defaults => tracing::debug!("no config file found, using defaults"),
    }
    config.apply_overrides(overrides);
    config.validate()?;
    Ok(config)
}

/// Slutkoden för `evaluate`: 1 om en kombinations konvertering avbröts, 3 om
/// träffandelen (lägsta över kombinationerna) är under `fail_under`, annars 0 (även
/// när frågor missar eller filer misslyckas).
pub fn evaluate_exit_code(report: &evaluate::Report, fail_under: Option<f64>) -> u8 {
    if report.has_errors() {
        return 1;
    }
    match (fail_under, report.min_hit_rate()) {
        (Some(min), Some(rate)) if rate < min => {
            tracing::error!(
                hit_rate = rate,
                fail_under = min,
                "question hit rate below threshold"
            );
            3
        }
        (Some(_), None) => {
            tracing::error!("--fail-under given but no questions were evaluated");
            3
        }
        _ => 0,
    }
}

/// Kör det valda underkommandot.
pub fn run(cli: Cli) -> anyhow::Result<ExitCode> {
    let config_path = cli.config.as_deref();
    let log_format = cli.log_format;
    match cli.command {
        Command::Healthcheck(args) => {
            let config = load_config(config_path, &Overrides::default())?;
            if args.watch {
                let Some(path) = config.watch.status_path(&config.state_dir) else {
                    anyhow::bail!("healthcheck --watch needs watch.status_file");
                };
                match crate::watch::status::check(&path, std::time::SystemTime::now()) {
                    Ok(msg) => println!("{msg}"),
                    Err(reason) => {
                        tracing::error!(reason, "watch is unhealthy");
                        return Ok(ExitCode::FAILURE);
                    }
                }
            } else {
                println!("ok");
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Watch(args) => {
            let mut config = load_config(config_path, &args.overrides.to_overrides())?;
            args.apply(&mut config);
            config.validate()?;
            tracing::debug!(?config, ?args, "watch requested");
            let opts = crate::watch::WatchOptions {
                src: args.src,
                dst: args.dst,
                discard_journal: args.discard_journal,
            };
            let outcome = crate::watch::run_blocking(&opts, &config, &default_services(&config)?)?;
            let value = serde_json::json!({ "watch": {
                "passes": outcome.passes,
                "signal": outcome.signal,
                "interrupted_pass": outcome.interrupted_pass,
                "exit_code": outcome.exit_code(),
            }});
            match log_format {
                LogFormat::Json => println!("{value}"),
                LogFormat::Text => println!(
                    "watch stopped after {} passes ({})",
                    outcome.passes,
                    outcome.signal.as_deref().unwrap_or("-")
                ),
            }
            Ok(ExitCode::from(outcome.exit_code()))
        }
        Command::Check(args) => {
            let (code, value) = check_dst(&args.dst);
            match log_format {
                LogFormat::Json => println!("{value}"),
                LogFormat::Text => {
                    let v = &value["check"]["violations"];
                    for line in v.as_array().into_iter().flatten() {
                        println!("violation: {}", line.as_str().unwrap_or_default());
                    }
                    if code == 0 {
                        println!("ok: {} satisfies the DST invariants", args.dst.display());
                    }
                }
            }
            if code != 0 {
                tracing::error!(dst = %args.dst.display(), "DST invariants violated");
            }
            Ok(ExitCode::from(code))
        }
        Command::Convert(args) => {
            let config = load_config(config_path, &args.overrides.to_overrides())?;
            if args.force_svg && !config.svg.enabled {
                return Err(CliError::ForceSvgWithoutSvg.into());
            }
            tracing::debug!(?config, ?args, "convert requested");
            let opts = RunOptions {
                src: args.src,
                dst: args.dst,
                dry_run: args.dry_run,
                force: args.force,
                force_svg: args.force_svg,
                prune: args.prune,
                discard_journal: args.discard_journal,
                ..RunOptions::default()
            };
            let (services, gates) = services_and_gates(&config)?;
            if args.sleep_after && gates.is_empty() {
                tracing::warn!(
                    "--sleep-after has no effect: no model gate is active (use --model-gate vllm-sleep)"
                );
            }
            let summary = if args.sleep_after && !gates.is_empty() && !args.dry_run {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(config.workers.clamp(1, 64))
                    .enable_all()
                    .build()?;
                rt.block_on(async {
                    let summary = pipeline::run(&opts, &config, &services).await;
                    gate::sleep_all(&gates).await;
                    summary
                })?
            } else {
                pipeline::run_blocking(&opts, &config, &services)?
            };
            match log_format {
                LogFormat::Json => println!("{}", serde_json::json!({ "summary": summary })),
                LogFormat::Text => print!("{}", summary.to_human()),
            }
            Ok(ExitCode::from(summary.exit_code()))
        }
        Command::Evaluate(args) => {
            let config = load_config(config_path, &args.overrides.to_overrides())?;
            if args.force_svg && !config.svg.enabled {
                return Err(CliError::ForceSvgWithoutSvg.into());
            }
            tracing::debug!(?config, ?args, "evaluate requested");
            let questions = args.questions.clone().or_else(|| {
                let p = PathBuf::from(evaluate::DEFAULT_QUESTIONS);
                p.is_file().then_some(p)
            });
            let opts = EvaluateOptions {
                src: args.src,
                dst: args.dst,
                questions,
                report_dir: args
                    .report_dir
                    .unwrap_or_else(|| config.state_dir.join("reports")),
                models: args.models,
                backends: args.backends,
                no_convert: args.no_convert,
                force: args.force,
                force_svg: args.force_svg,
                prune: args.prune,
                notes: args.note,
                report_label: args.report_label,
            };
            let services = |c: &Config| default_services(c).map_err(|e| format!("{e:#}"));
            let eval = evaluate::run(&opts, &config, &services)?;
            let code = evaluate_exit_code(&eval.report, args.fail_under);
            let hit_rate = eval.report.min_hit_rate();
            match log_format {
                LogFormat::Json => println!(
                    "{}",
                    serde_json::json!({ "evaluate": {
                        "report": eval.report_path,
                        "hit_rate": hit_rate,
                        "fail_under": args.fail_under,
                        "errors": eval.report.has_errors(),
                        "exit_code": code,
                    }})
                ),
                LogFormat::Text => {
                    println!("report: {}", eval.report_path.display());
                    if let Some(r) = hit_rate {
                        println!("question hit rate: {:.3}", r);
                    }
                }
            }
            Ok(ExitCode::from(code))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("docmirror").chain(args.iter().copied()))
    }

    #[test]
    fn command_definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn convert_minimal() {
        let cli = parse(&["convert", "/src", "/dst"]).unwrap();
        let Command::Convert(a) = cli.command else {
            panic!("expected convert");
        };
        assert_eq!(a.src, "/src");
        assert_eq!(a.dst, PathBuf::from("/dst"));
        assert!(!a.dry_run && !a.force && !a.force_svg && !a.prune);
        assert_eq!(a.overrides.to_overrides(), Overrides::default());
        assert_eq!(cli.log_format, LogFormat::Json);
        assert_eq!(cli.log_level, tracing::Level::INFO);
    }

    #[test]
    fn convert_all_flags() {
        let cli = parse(&[
            "convert",
            "file:///src/avtal",
            "/dst",
            "--model",
            "2b",
            "--no-vlm",
            "--workers",
            "8",
            "--dry-run",
            "--force",
            "--force-svg",
            "--prune",
            "--discard-journal",
            "--include-hidden",
            "--source-url-base",
            "file://filserver.example/projekt/",
            "--docling-backend",
            "py",
            "--config",
            "/tmp/c.toml",
            "--log-format",
            "text",
        ])
        .unwrap();
        assert_eq!(cli.config, Some(PathBuf::from("/tmp/c.toml")));
        assert_eq!(cli.log_format, LogFormat::Text);
        let Command::Convert(a) = cli.command else {
            panic!("expected convert");
        };
        assert_eq!(a.src, "file:///src/avtal");
        assert!(a.dry_run && a.force && a.force_svg && a.prune && a.discard_journal);
        let o = a.overrides.to_overrides();
        assert_eq!(o.model, Some(VlmModel::B2));
        assert!(o.no_vlm && !o.no_svg && o.include_hidden);
        assert_eq!(o.workers, Some(8));
        assert_eq!(
            o.source_url_base.as_deref(),
            Some("file://filserver.example/projekt/")
        );
        assert_eq!(o.docling_backend, Some(DoclingBackend::Py));
    }

    #[test]
    fn convert_requires_src_and_dst() {
        assert!(parse(&["convert"]).is_err());
        assert!(parse(&["convert", "/src"]).is_err());
    }

    #[test]
    fn force_svg_conflicts_with_no_svg() {
        let path = std::env::temp_dir().join(format!("docmirror-fsvg-{}.toml", std::process::id()));
        std::fs::write(&path, "").unwrap();
        let p = path.to_str().unwrap();
        let cli = parse(&[
            "--config",
            p,
            "convert",
            "/s",
            "/d",
            "--force-svg",
            "--no-svg",
        ])
        .unwrap();
        let err = run(cli).unwrap_err();
        std::fs::remove_file(&path).unwrap();
        assert!(
            matches!(
                err.downcast_ref::<CliError>(),
                Some(CliError::ForceSvgWithoutSvg)
            ),
            "{err}"
        );
    }

    #[test]
    fn invalid_values_are_rejected() {
        assert!(parse(&["convert", "/s", "/d", "--model", "7b"]).is_err());
        assert!(parse(&["convert", "/s", "/d", "--workers", "0"]).is_err());
        assert!(parse(&["convert", "/s", "/d", "--docling-backend", "java"]).is_err());
    }

    #[test]
    fn fr21_evaluate_args() {
        assert!(parse(&["evaluate"]).is_err());
        let cli = parse(&["evaluate", "/src", "/dst"]).unwrap();
        let Command::Evaluate(a) = cli.command else {
            panic!("expected evaluate");
        };
        assert_eq!(a.src, "/src");
        assert_eq!(a.dst, PathBuf::from("/dst"));
        assert!(a.questions.is_none() && a.report_dir.is_none());
        assert!(a.models.is_empty() && a.backends.is_empty());
        assert!(!a.no_convert && a.fail_under.is_none());

        let cli = parse(&[
            "evaluate",
            "/src",
            "/dst",
            "--questions",
            "/q.jsonl",
            "--report-dir",
            "/r",
            "--models",
            "500m,2b",
            "--backends",
            "rs,py",
            "--force",
            "--note",
            "a",
            "--note",
            "b",
            "--fail-under",
            "0.9",
            "--no-svg",
        ])
        .unwrap();
        let Command::Evaluate(a) = cli.command else {
            panic!("expected evaluate");
        };
        assert_eq!(a.models, [VlmModel::M500, VlmModel::B2]);
        assert_eq!(a.backends, [DoclingBackend::Rs, DoclingBackend::Py]);
        assert_eq!(a.report_dir, Some(PathBuf::from("/r")));
        assert_eq!(a.note, ["a", "b"]);
        assert_eq!(a.fail_under, Some(0.9));
        assert!(a.force && a.overrides.no_svg);
        assert!(parse(&["evaluate", "/s", "/d", "--fail-under", "1.5"]).is_err());
        assert!(parse(&["evaluate", "/s", "/d", "--models", "7b"]).is_err());
        assert!(parse(&["evaluate", "/s", "/d", "--no-convert", "--force"]).is_err());
    }

    #[test]
    fn healthcheck_parses_and_succeeds_with_defaults() {
        let cli = parse(&["healthcheck"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Healthcheck(HealthcheckArgs { watch: false })
        ));
        let cli = parse(&["healthcheck", "--watch"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Healthcheck(HealthcheckArgs { watch: true })
        ));
    }

    #[test]
    fn wp11_watch_args() {
        assert!(parse(&["watch", "/src"]).is_err());
        let cli = parse(&["watch", "/src", "/dst"]).unwrap();
        let Command::Watch(a) = cli.command else {
            panic!("expected watch");
        };
        let mut c = Config::default();
        a.apply(&mut c);
        assert_eq!(c, Config::default());
        let cli = parse(&[
            "watch",
            "/src",
            "/dst",
            "--poll-interval",
            "600",
            "--settle",
            "30",
            "--events",
            "off",
            "--no-prune",
            "--no-vlm",
            "--discard-journal",
        ])
        .unwrap();
        let Command::Watch(a) = cli.command else {
            panic!("expected watch");
        };
        a.apply(&mut c);
        assert_eq!(c.watch.poll_interval_secs, 600);
        assert_eq!(c.watch.settle_secs, 30);
        assert_eq!(c.watch.events, EventsMode::Off);
        assert!(!c.watch.prune && a.discard_journal && a.overrides.no_vlm);
        assert!(parse(&["watch", "/s", "/d", "--poll-interval", "0"]).is_err());
        assert!(parse(&["watch", "/s", "/d", "--events", "inotify"]).is_err());
        assert!(parse(&["watch", "/s", "/d", "--force"]).is_err());
    }

    #[test]
    fn wp11_healthcheck_watch_status() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = tmp.path().join("c.toml");
        std::fs::write(
            &cfg,
            format!("state_dir = {:?}\n", tmp.path().to_str().unwrap()),
        )
        .unwrap();
        let c = cfg.to_str().unwrap();
        let code = |args: &[&str]| run(parse(args).unwrap()).unwrap();
        assert_eq!(code(&["--config", c, "healthcheck"]), ExitCode::SUCCESS);
        assert_eq!(
            code(&["--config", c, "healthcheck", "--watch"]),
            ExitCode::FAILURE,
            "no status file yet"
        );
        let mut s = crate::watch::status::WatchStatus {
            stale_after_secs: 300,
            state: "idle".to_owned(),
            ..Default::default()
        };
        s.beat(std::time::SystemTime::now());
        s.write(&tmp.path().join("watch-status.json")).unwrap();
        assert_eq!(
            code(&["--config", c, "healthcheck", "--watch"]),
            ExitCode::SUCCESS
        );
    }

    #[test]
    fn healthcheck_fails_on_missing_explicit_config() {
        let cli = parse(&["--config", "/nonexistent/c.toml", "healthcheck"]).unwrap();
        assert!(run(cli).is_err());
    }

    #[test]
    fn convert_fails_on_missing_config_or_source() {
        let cli = parse(&["--config", "/nonexistent/c.toml", "convert", "/s", "/d"]).unwrap();
        // Saknad uttrycklig konfigurationsfil ger fel innan något annat händer.
        assert!(run(cli).is_err());
        let path = std::env::temp_dir().join(format!("docmirror-cli-{}.toml", std::process::id()));
        std::fs::write(&path, "").unwrap();
        let cli = parse(&[
            "--config",
            path.to_str().unwrap(),
            "convert",
            "/nonexistent-src",
            "/nonexistent-dst",
        ])
        .unwrap();
        let err = run(cli).unwrap_err();
        std::fs::remove_file(&path).unwrap();
        assert!(err.to_string().contains("not a directory"), "{err}");
    }

    #[test]
    fn nfr03_check_subcommand() {
        let cli = parse(&["check", "/dst"]).unwrap();
        let Command::Check(a) = cli.command else {
            panic!("expected check");
        };
        assert_eq!(a.dst, PathBuf::from("/dst"));
        assert!(parse(&["check"]).is_err());

        let tmp = tempfile::tempdir().unwrap();
        let (code, value) = check_dst(tmp.path());
        assert_eq!(code, 0, "{value}");
        assert_eq!(value["check"]["ok"], true);
        // En främmande fil i DST är ett brott.
        std::fs::write(tmp.path().join("run.log"), "x").unwrap();
        let (code, value) = check_dst(tmp.path());
        assert_eq!(code, 1);
        assert_eq!(value["check"]["ok"], false);
        assert!(!value["check"]["violations"].as_array().unwrap().is_empty());
        // Ett DST som inte finns är också ett fel.
        let (code, _) = check_dst(&tmp.path().join("missing"));
        assert_eq!(code, 1);
    }

    #[test]
    fn fr21_report_label() {
        let cli = parse(&["evaluate", "/s", "/d", "--report-label", "cpu"]).unwrap();
        let Command::Evaluate(a) = cli.command else {
            panic!("expected evaluate");
        };
        assert_eq!(a.report_label.as_deref(), Some("cpu"));
        for bad in ["", "a/b", "..", ".x", "a b", "å"] {
            assert!(
                parse(&["evaluate", "/s", "/d", "--report-label", bad]).is_err(),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn wp10_remote_overrides_and_api_keys_from_env_only() {
        let cli = parse(&[
            "convert",
            "/src",
            "/dst",
            "--vlm-url",
            "https://vlm.example/v1",
            "--svg-url",
            "https://svg.example/v1",
            "--svg-timeout-secs",
            "7200",
        ])
        .unwrap();
        let Command::Convert(a) = cli.command else {
            panic!("expected convert");
        };
        let o = a.overrides.to_overrides_with(|name| match name {
            VLM_API_KEY_ENV => Some("vlm-hemlig".to_owned()),
            SVG_API_KEY_ENV => Some(" ".to_owned()),
            _ => None,
        });
        assert_eq!(o.vlm_url.as_deref(), Some("https://vlm.example/v1"));
        assert_eq!(o.svg_url.as_deref(), Some("https://svg.example/v1"));
        assert_eq!(o.svg_timeout_secs, Some(7200));
        assert_eq!(
            o.vlm_api_key.as_ref().map(Secret::expose),
            Some("vlm-hemlig")
        );
        assert_eq!(o.svg_api_key, None, "blank key is ignored");
        assert!(!format!("{o:?}").contains("hemlig"));
        // Ingen flagga för nycklarna (de skulle synas i processlistan).
        assert!(parse(&["convert", "/src", "/dst", "--vlm-api-key", "x"]).is_err());
        assert!(parse(&["convert", "/src", "/dst", "--svg-timeout-secs", "0"]).is_err());
    }

    #[test]
    fn missing_subcommand_is_an_error() {
        assert!(parse(&[]).is_err());
    }

    #[test]
    fn wp11_sleep_after_and_model_gate() {
        let cli = parse(&[
            "convert",
            "/src",
            "/dst",
            "--sleep-after",
            "--model-gate",
            "vllm-sleep",
        ])
        .unwrap();
        let Command::Convert(a) = cli.command else {
            panic!("expected convert");
        };
        assert!(a.sleep_after);
        assert_eq!(
            a.overrides.to_overrides_with(|_| None).model_gate,
            Some(GateBackend::VllmSleep)
        );
        assert!(parse(&["convert", "/src", "/dst", "--model-gate", "svcctl"]).is_err());
    }
}
