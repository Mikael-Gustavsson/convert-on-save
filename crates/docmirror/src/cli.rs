//! Kommandoradsgränssnittet (`clap`) och körning av underkommandona.
//!
//! Underkommandon:
//!
//! - `convert SRC DST`: speglar källträdet till målträdet ([`crate::pipeline`]). Slutkod
//!   0 utan fel, 2 om någon fil misslyckades, 1 vid fel som avbröt körningen.
//! - `evaluate`: kör utvärderingen och skriver rapport till `/state/reports/` (WP8).
//! - `healthcheck`: läser och validerar konfigurationen och avslutar med kod 0 om den är
//!   giltig, annars 1. Används som `healthcheck` i `compose.yaml`, eftersom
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
use crate::config::{Config, ConfigSource, DoclingBackend, Overrides, VlmModel};
use crate::converters::{Converter, ConverterRegistry, UnsupportedConverter};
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
    let client = Arc::new(DoclingClient::from_config(config)?);
    let map = MapOptions {
        skip_page_furniture: config.docling.skip_page_furniture,
    };
    let native: Arc<dyn Converter> =
        Arc::new(DoclingConverter::new(client.clone(), Route::Native, map));
    let vlm: Arc<dyn Converter> = if config.vlm.enabled {
        Arc::new(
            DoclingConverter::new(client, Route::Vlm, map)
                .with_vlm_check(VlmCheck::from_config(config)?),
        )
    } else {
        Arc::new(UnsupportedConverter::with_reason(
            "VLM-vägen är avstängd (--no-vlm)",
        ))
    };
    Ok(Services {
        converters: ConverterRegistry {
            native,
            vlm,
            unsupported: Arc::new(UnsupportedConverter::new()),
        },
        images: Arc::new(SvgProcessor::from_config(config)?),
    })
}

/// Fel som hör till CLI-lagret.
#[derive(Debug, Error)]
pub enum CliError {
    /// Underkommandot finns i gränssnittet men är inte implementerat ännu.
    #[error("`docmirror {command}` is not implemented yet (planned in {work_package})")]
    NotImplemented {
        /// Underkommandots namn.
        command: &'static str,
        /// Arbetspaketet där det implementeras.
        work_package: &'static str,
    },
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
    /// Kontrollera att konfigurationen går att läsa och är giltig (kod 0 = frisk).
    Healthcheck,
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
}

impl OverrideArgs {
    /// Översätter flaggorna till [`Overrides`].
    pub fn to_overrides(&self) -> Overrides {
        Overrides {
            source_url_base: self.source_url_base.clone(),
            include_hidden: self.include_hidden,
            workers: self.workers.map(usize::from),
            model: self.model,
            no_svg: self.no_svg,
            no_vlm: self.no_vlm,
            docling_backend: self.docling_backend,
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

    /// Överstyrningar av konfigurationen.
    #[command(flatten)]
    pub overrides: OverrideArgs,
}

/// Argument till `evaluate`.
#[derive(Debug, Clone, Args)]
pub struct EvaluateArgs {
    /// Korpus att konvertera.
    #[arg(long, default_value = "/src")]
    pub src: String,

    /// Målträd för utvärderingskörningen.
    #[arg(long, default_value = "/dst")]
    pub dst: PathBuf,

    /// Frågor för sök- och spårbarhetstestet (JSONL).
    #[arg(long, value_name = "PATH")]
    pub questions: Option<PathBuf>,

    /// Katalog för rapporten (standard: <state_dir>/reports).
    #[arg(long, value_name = "PATH")]
    pub report_dir: Option<PathBuf>,

    /// Överstyrningar av konfigurationen.
    #[command(flatten)]
    pub overrides: OverrideArgs,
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

/// Kör det valda underkommandot.
pub fn run(cli: Cli) -> anyhow::Result<ExitCode> {
    let config_path = cli.config.as_deref();
    let log_format = cli.log_format;
    match cli.command {
        Command::Healthcheck => {
            load_config(config_path, &Overrides::default())?;
            println!("ok");
            Ok(ExitCode::SUCCESS)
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
            };
            let summary = pipeline::run_blocking(&opts, &config, &default_services(&config)?)?;
            match log_format {
                LogFormat::Json => println!("{}", serde_json::json!({ "summary": summary })),
                LogFormat::Text => print!("{}", summary.to_human()),
            }
            Ok(ExitCode::from(summary.exit_code()))
        }
        Command::Evaluate(args) => {
            let config = load_config(config_path, &args.overrides.to_overrides())?;
            tracing::debug!(?config, ?args, "evaluate requested");
            Err(CliError::NotImplemented {
                command: "evaluate",
                work_package: "WP8",
            }
            .into())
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
        assert!(a.dry_run && a.force && a.force_svg && a.prune);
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
    fn evaluate_defaults() {
        let cli = parse(&["evaluate"]).unwrap();
        let Command::Evaluate(a) = cli.command else {
            panic!("expected evaluate");
        };
        assert_eq!(a.src, "/src");
        assert_eq!(a.dst, PathBuf::from("/dst"));
        assert!(a.questions.is_none());
    }

    #[test]
    fn healthcheck_parses_and_succeeds_with_defaults() {
        let cli = parse(&["healthcheck"]).unwrap();
        assert!(matches!(cli.command, Command::Healthcheck));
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
    fn missing_subcommand_is_an_error() {
        assert!(parse(&[]).is_err());
    }
}
