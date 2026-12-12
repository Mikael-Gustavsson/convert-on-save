//! Typad konfiguration för `docmirror`.
//!
//! Konfigurationen läses från en TOML-fil (`config.toml`, monterad på
//! [`DEFAULT_CONFIG_PATH`] i containern). Saknade nycklar får standardvärden, okända
//! nycklar ger fel så att stavfel upptäcks. Prioritetsordning, lägst först:
//!
//! 1. standardvärden ([`Config::default`]),
//! 2. konfigurationsfilen,
//! 3. miljövariabler och CLI-flaggor ([`Overrides`], se `cli`).
//!
//! Exempelfilen `config.toml` i projektroten ska alltid motsvara standardvärdena; det
//! kontrolleras av ett enhetstest.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Standardsökväg till konfigurationsfilen i containern.
pub const DEFAULT_CONFIG_PATH: &str = "/config/config.toml";

/// Fel vid inläsning eller validering av konfigurationen.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// Filen kunde inte läsas.
    #[error("cannot read config file {path}: {source}")]
    Read {
        /// Sökvägen som lästes.
        path: PathBuf,
        /// Underliggande I/O-fel.
        #[source]
        source: std::io::Error,
    },
    /// Filen är inte giltig TOML eller matchar inte schemat.
    #[error("cannot parse config file {path}: {source}")]
    Parse {
        /// Sökvägen som lästes.
        path: PathBuf,
        /// Underliggande parsningsfel.
        #[source]
        source: Box<toml::de::Error>,
    },
    /// Ett värde ligger utanför tillåtet intervall.
    #[error("invalid config value `{key}`: {reason}")]
    Invalid {
        /// Nyckel i punktnotation, t.ex. `svg.temperature`.
        key: &'static str,
        /// Förklaring.
        reason: String,
    },
}

/// Varifrån konfigurationen kom (för loggning).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigSource {
    /// Inläst från angiven fil.
    File(PathBuf),
    /// Ingen fil angavs och standardfilen saknades; standardvärden används.
    Defaults,
}

/// Docling-backend: Rust-porten eller Python-originalet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum DoclingBackend {
    /// `docling-rs-serve` (standard).
    #[default]
    Rs,
    /// Python-`docling-serve` (profilen `docling-py`).
    Py,
}

/// Hur `docmirror` väcker och söver en modelltjänst (WP11.2, [`crate::clients::gate`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum GateBackend {
    /// Tjänsten är alltid vaken (standard).
    #[default]
    None,
    /// vLLM:s sömnläge: `POST /wake_up` före arbete, `POST /sleep?level=1&mode=wait`
    /// efter `idle_secs` utan anrop. Kräver `--enable-sleep-mode` och
    /// `VLLM_SERVER_DEV_MODE=1` i tjänsten (bara GPU).
    VllmSleep,
}

/// Väckning och sömn för en modelltjänst (`[vlm.gate]`, `[svg.gate]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GateConfig {
    /// `none` eller `vllm-sleep`.
    pub backend: GateBackend,
    /// Sekunder utan anrop innan tjänsten söves (0 = söv aldrig under körningen).
    pub idle_secs: u64,
    /// Längsta väntan på att tjänsten vaknar (s).
    pub wake_timeout_secs: u64,
}

impl Default for GateConfig {
    fn default() -> Self {
        Self {
            backend: GateBackend::None,
            idle_secs: 600,
            wake_timeout_secs: 120,
        }
    }
}

/// En hemlighet (API-nyckel, WP10). Visas aldrig: `Debug` ger `Secret(***)` och
/// serialisering ger `"***"`, så att `tracing::debug!(?config)` och liknande aldrig
/// skriver ut nyckeln.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    /// En hemlighet; tom sträng (efter trimning) ger `None`.
    pub fn new(value: impl Into<String>) -> Option<Self> {
        let value = value.into().trim().to_owned();
        (!value.is_empty()).then_some(Self(value))
    }

    /// Värdet (bara för att sätta `Authorization`-huvudet).
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

impl Serialize for Secret {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str("***")
    }
}

/// Granite Docling V2-modell i `granite-vlm`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, clap::ValueEnum)]
pub enum VlmModel {
    /// `ibm-granite/granite-docling-v2-500m` (standard).
    #[default]
    #[serde(rename = "500m")]
    #[value(name = "500m")]
    M500,
    /// `ibm-granite/granite-docling-v2-2b`.
    #[serde(rename = "2b")]
    #[value(name = "2b")]
    B2,
}

impl VlmModel {
    /// Namnet i konfiguration, CLI och `GRANITE_MODEL`: `500m` eller `2b`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::M500 => "500m",
            Self::B2 => "2b",
        }
    }

    /// Hugging Face-repo-id (också `--served-model-name` i `granite-vlm`).
    pub fn repo_id(self) -> &'static str {
        match self {
            Self::M500 => "ibm-granite/granite-docling-v2-500m",
            Self::B2 => "ibm-granite/granite-docling-v2-2b",
        }
    }

    /// Låst Hugging Face-revision (se `docs/steg0-modeller.md`).
    pub fn revision(self) -> &'static str {
        match self {
            Self::M500 => "5c755096c2bda47ca448794fb842f758dd959a58",
            Self::B2 => "1188de9c73d1944d15bbd03ea8691fffe9d1ac09",
        }
    }

    /// Om modellen har täthetsrouterns fina väg (bara 500M).
    pub fn has_fine_route(self) -> bool {
        matches!(self, Self::M500)
    }
}

/// Hela konfigurationen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Bas för `source_url`, t.ex. `file://filserver.example/projekt/`, en UNC-sökväg
    /// eller en `https://`-adress. Saknas den används `source_path` och en varning loggas.
    pub source_url_base: Option<String>,
    /// Jämför målsökvägar skiftlägesokänsligt vid kollisionskontroll.
    pub case_insensitive_target: bool,
    /// Ta med dolda filer och kataloger.
    pub include_hidden: bool,
    /// Följ symlänkar (standard: nej).
    pub follow_symlinks: bool,
    /// Glob-mönster (relativa `SRC`) som undantas helt: ingen `.md`, ingen indexpost.
    /// Jämförs mot sökvägens NFC-form.
    pub exclude: Vec<String>,
    /// Jämför `exclude`, `temp_file_patterns` och markörfilens namn skiftlägesokänsligt
    /// (granskningsfix 7).
    pub exclude_case_insensitive: bool,
    /// Markörfil som undantar katalogen den ligger i och allt under den.
    pub ignore_marker: String,
    /// Temporära filer som alltid hoppas över (glob mot filnamnet).
    pub temp_file_patterns: Vec<String>,
    /// Parallellism för crawl och I/O.
    pub workers: usize,
    /// `_index.jsonl` skrivs om atomiskt efter så här många filer.
    pub checkpoint_interval: usize,
    /// Katalog för journal, loggar, rapporter och cache (aldrig inuti `DST`).
    pub state_dir: PathBuf,
    /// Källfiler större än så här (byte) konverteras inte (status `unsupported`,
    /// granskningsfix 14).
    pub max_file_size: u64,
    /// Sekunder som pågående filer får på sig efter SIGTERM/SIGINT innan de avbryts
    /// (granskningsfix 9).
    pub shutdown_grace_secs: u64,
    /// Textnormalisering.
    pub normalize: NormalizeConfig,
    /// Bildflöde.
    pub images: ImagesConfig,
    /// Gemensamma HTTP-inställningar.
    pub http: HttpConfig,
    /// Docling-tjänsten.
    pub docling: DoclingConfig,
    /// VLM-vägen (Granite Docling V2 i `granite-vlm`).
    pub vlm: VlmConfig,
    /// SVG-vektorisering (`svg-worker`).
    pub svg: SvgConfig,
    /// Bevakningsläget `docmirror watch` (WP11).
    pub watch: WatchConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            source_url_base: None,
            case_insensitive_target: true,
            include_hidden: false,
            follow_symlinks: false,
            exclude: Vec::new(),
            exclude_case_insensitive: true,
            ignore_marker: ".docmirror-ignore".to_owned(),
            temp_file_patterns: vec!["~$*".to_owned(), ".~lock.*#".to_owned(), "*.tmp".to_owned()],
            workers: 4,
            checkpoint_interval: 50,
            state_dir: PathBuf::from("/state"),
            max_file_size: 512 * 1024 * 1024,
            shutdown_grace_secs: 60,
            normalize: NormalizeConfig::default(),
            images: ImagesConfig::default(),
            http: HttpConfig::default(),
            docling: DoclingConfig::default(),
            vlm: VlmConfig::default(),
            svg: SvgConfig::default(),
            watch: WatchConfig::default(),
        }
    }
}

/// Regler för textnormalisering; varje regel kan stängas av.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NormalizeConfig {
    /// Unicode NFC i innehållet.
    pub nfc: bool,
    /// Expandera typografiska ligaturer (`ﬁ` → `fi`).
    pub expand_ligatures: bool,
    /// Ta bort mjuka bindestreck (U+00AD).
    pub remove_soft_hyphens: bool,
    /// Ta bort nollbreddstecken.
    pub remove_zero_width: bool,
    /// Ett stycke per rad.
    pub join_paragraph_lines: bool,
    /// Slå ihop säker avstavning över radbrytning (`doku-` + `ment`).
    pub dehyphenate: bool,
    /// Slå ihop radbrytningar i tabellceller.
    pub join_table_cell_lines: bool,
}

impl Default for NormalizeConfig {
    fn default() -> Self {
        Self {
            nfc: true,
            expand_ligatures: true,
            remove_soft_hyphens: true,
            remove_zero_width: true,
            join_paragraph_lines: true,
            dehyphenate: true,
            join_table_cell_lines: true,
        }
    }
}

/// Bildflödet: tröskel och klassificering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ImagesConfig {
    /// Bilder vars kortaste sida är mindre än detta (px) hoppas över.
    pub min_side_px: u32,
    /// Klassificering diagram/foto.
    pub classification: ClassificationConfig,
}

impl Default for ImagesConfig {
    fn default() -> Self {
        Self {
            min_side_px: 32,
            classification: ClassificationConfig::default(),
        }
    }
}

/// Tröskelvärden för klassificering av bilder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClassificationConfig {
    /// Använd Doclings bildklassificerare när backenden ger en klass.
    pub use_docling_classifier: bool,
    /// Docling-klasser som räknas som foto.
    pub photo_classes: Vec<String>,
    /// Docling-klasser som inte säger något om innehållet; heuristiken avgör. Alla
    /// klasser som varken står här eller i `photo_classes` räknas som diagram.
    pub heuristic_classes: Vec<String>,
    /// Lägsta konfidens för att Doclings klass ska användas; annars heuristik.
    pub min_confidence: f64,
    /// Heuristik: högst så här många unika färger för att räknas som diagram.
    pub diagram_max_unique_colors: u32,
    /// Heuristik: minsta andel plana punkter (grannar skiljer högst 2 per kanal) för
    /// att räknas som diagram trots många färger (kantutjämning, JPEG-brus).
    pub diagram_min_flat_ratio: f64,
}

impl Default for ClassificationConfig {
    fn default() -> Self {
        Self {
            use_docling_classifier: true,
            photo_classes: vec!["photograph".to_owned()],
            heuristic_classes: vec![
                "other".to_owned(),
                "full_page_image".to_owned(),
                "page_thumbnail".to_owned(),
            ],
            min_confidence: 0.3,
            diagram_max_unique_colors: 1024,
            diagram_min_flat_ratio: 0.8,
        }
    }
}

/// Gemensamma inställningar för alla HTTP-anrop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HttpConfig {
    /// Tidsgräns för att etablera anslutning (s).
    pub connect_timeout_secs: u64,
    /// Antal omförsök efter första försöket.
    pub max_retries: u32,
    /// Första väntetid vid backoff (ms); fördubblas per försök.
    pub backoff_initial_ms: u64,
    /// Längsta väntetid vid backoff (ms).
    pub backoff_max_ms: u64,
    /// Extra CA-certifikat (PEM, en eller flera) för `https://`-tjänster med egen CA,
    /// utöver de inbyggda Mozilla-rötterna och `SSL_CERT_FILE` (WP10).
    pub extra_ca_file: Option<PathBuf>,
}

impl Default for HttpConfig {
    fn default() -> Self {
        Self {
            connect_timeout_secs: 10,
            max_retries: 3,
            backoff_initial_ms: 500,
            backoff_max_ms: 30_000,
            extra_ca_file: None,
        }
    }
}

/// Docling-tjänsten.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DoclingConfig {
    /// `rs` (docling-rs-serve) eller `py` (docling-serve).
    pub backend: DoclingBackend,
    /// Bas-URL.
    pub url: String,
    /// Tidsgräns per anrop (s).
    pub timeout_secs: u64,
    /// `document_timeout` som skickas till Docling (s); ger delresultat.
    pub document_timeout_secs: u64,
    /// Högst så här många samtidiga anrop.
    pub max_concurrency: usize,
    /// OCR-motor. Inbyggda PP-OCR klarar bara `en`/`ch`, därför `tesseract`.
    pub ocr_engine: String,
    /// OCR-språk (Tesseract-kod).
    pub ocr_lang: String,
    /// Begär Doclings bildklassificering.
    pub picture_classification: bool,
    /// Begär OCR av text i bilder.
    pub picture_ocr: bool,
    /// Hoppa över sidhuvud och sidfot (`page_header`/`page_footer`).
    pub skip_page_furniture: bool,
    /// Största tillåtna svar från Docling i byte; större ger `failed` (granskningsfix 14).
    pub max_response_bytes: u64,
}

impl Default for DoclingConfig {
    fn default() -> Self {
        Self {
            backend: DoclingBackend::Rs,
            url: "http://docling:5001".to_owned(),
            timeout_secs: 900,
            document_timeout_secs: 600,
            max_concurrency: 2,
            ocr_engine: "tesseract".to_owned(),
            ocr_lang: "swe".to_owned(),
            picture_classification: true,
            picture_ocr: true,
            skip_page_furniture: true,
            max_response_bytes: 256 * 1024 * 1024,
        }
    }
}

/// VLM-vägen med Granite Docling V2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VlmConfig {
    /// Slå på VLM-vägen (`--no-vlm` stänger av).
    pub enabled: bool,
    /// `500m` eller `2b`.
    pub model: VlmModel,
    /// Skicka `fine_route=true` för alla sidor (bara 500M). Täthetsroutern kan inte
    /// köras på klientsidan; värdet sätts i praktiken av `docling`
    /// (`GRANITE_FINE_ROUTE` i `compose.yaml`) och ska stämma med det.
    pub fine_route: bool,
    /// Temperatur (Docling skickar 0 för Granite Docling V2).
    pub temperature: f64,
    /// Största antal genererade token per sida.
    pub max_tokens: u32,
    /// Bas-URL till `granite-vlm` (för hälsokontroll; Docling anropar den direkt).
    pub url: String,
    /// API-nyckel för `vlm.url` (`Authorization: Bearer`), t.ex. en fjärrmotor (WP10).
    /// Sätts helst med `DOCMIRROR_VLM_API_KEY`, inte i en incheckad fil. Docling får
    /// samma nyckel via `DOCLING_RS_VLM_API_KEY` i compose.
    pub api_key: Option<Secret>,
    /// Tidsgräns per anrop (s).
    pub timeout_secs: u64,
    /// Högst så här många samtidiga anrop.
    pub max_concurrency: usize,
    /// Färre icke-blanka tecken per sida i textlagret (OCR-text räknas inte) än så här
    /// räknas som skannat (omroutning till VLM).
    pub min_chars_per_page: usize,
    /// Väckning och sömn av `granite-vlm` (WP11.2).
    pub gate: GateConfig,
}

impl Default for VlmConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            model: VlmModel::M500,
            fine_route: true,
            temperature: 0.0,
            max_tokens: 8192,
            url: "http://granite-vlm:8000/v1".to_owned(),
            api_key: None,
            timeout_secs: 600,
            max_concurrency: 4,
            min_chars_per_page: 50,
            gate: GateConfig::default(),
        }
    }
}

/// Vektorisering med Unlimited-SVG i `svg-worker`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SvgConfig {
    /// Slå på vektorisering (`--no-svg` stänger av).
    pub enabled: bool,
    /// Bas-URL till det OpenAI-kompatibla API:t.
    pub url: String,
    /// API-nyckel för `svg.url` (`Authorization: Bearer`), t.ex. en fjärrmotor (WP10).
    /// Sätts helst med `DOCMIRROR_SVG_API_KEY`, inte i en incheckad fil.
    pub api_key: Option<Secret>,
    /// `--served-model-name` i `svg-worker`.
    pub model: String,
    /// Hugging Face-repot (för `model` i indexet).
    pub model_repo: String,
    /// Låst Hugging Face-revision (ingår i `svg_params`).
    pub model_revision: String,
    /// Temperatur för första försöket.
    pub temperature: f64,
    /// Temperatur för det enda omförsöket (0 skulle ge samma svar igen).
    pub retry_temperature: f64,
    /// `max_tokens` per anrop.
    pub max_tokens: u32,
    /// Största tillåtna SVG i byte; större räknas som misslyckad.
    pub max_svg_bytes: u64,
    /// Tidsgräns per anrop (s).
    pub timeout_secs: u64,
    /// Högst så här många samtidiga anrop (vLLM körs med `--max-num-seqs 1`).
    pub max_concurrency: usize,
    /// Väckning och sömn av `svg-worker` (WP11.2).
    pub gate: GateConfig,
}

impl Default for SvgConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            url: "http://svg-worker:8000/v1".to_owned(),
            api_key: None,
            model: "Unlimited-SVG".to_owned(),
            model_repo: "baidu/Unlimited-SVG".to_owned(),
            model_revision: "b639846504cd82058351bd2db65da17c4a848b6c".to_owned(),
            temperature: 0.0,
            retry_temperature: 0.3,
            max_tokens: 30_000,
            max_svg_bytes: 1_048_576,
            timeout_secs: 1800,
            max_concurrency: 1,
            gate: GateConfig::default(),
        }
    }
}

/// Händelsekällan i `watch` (WP11.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum EventsMode {
    /// inotify om `SRC` ligger på ett filsystem där det fungerar (enligt
    /// `/proc/self/mountinfo`), annars bara polling (standard).
    #[default]
    Auto,
    /// inotify även om filsystemet inte ser ut att stödja det (polling finns kvar).
    On,
    /// Bara polling.
    Off,
}

impl EventsMode {
    /// Namnet i konfiguration och CLI.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::On => "on",
            Self::Off => "off",
        }
    }
}

/// Bevakningsläget `docmirror watch` (WP11).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WatchConfig {
    /// Sekunder mellan passen när inget händer (räknat från förra passets slut).
    pub poll_interval_secs: u64,
    /// Filer vars mtime är yngre än så här skjuts upp till ett senare pass.
    pub settle_secs: u64,
    /// `auto`, `on` eller `off` (inotify).
    pub events: EventsMode,
    /// Väntan efter senaste händelsen innan passet startar (ms).
    pub event_debounce_ms: u64,
    /// Daglig full avstämning (SHA-256 av alla filer), lokal tid `HH:MM` enligt `TZ`;
    /// `off` stänger av den.
    pub full_reconcile_at: String,
    /// Full avstämning med fast intervall i sekunder i stället för `full_reconcile_at`
    /// (0 = använd `full_reconcile_at`).
    pub full_reconcile_interval_secs: u64,
    /// Ta bort utdata för försvunna källor (`--no-prune` stänger av).
    pub prune: bool,
    /// Spärr: ett pass får ta bort högst den här andelen av dokumenten.
    pub max_delete_ratio: f64,
    /// Så här många borttagningar per pass tillåts alltid (små träd).
    pub max_delete_floor: usize,
    /// Statusfil (JSON) för övervakning och `healthcheck --watch`. Relativ sökväg
    /// räknas från `state_dir`; tom sträng stänger av den.
    pub status_file: String,
}

impl Default for WatchConfig {
    fn default() -> Self {
        Self {
            poll_interval_secs: 60,
            settle_secs: 10,
            events: EventsMode::Auto,
            event_debounce_ms: 2000,
            full_reconcile_at: "03:00".to_owned(),
            full_reconcile_interval_secs: 0,
            prune: true,
            max_delete_ratio: 0.2,
            max_delete_floor: 10,
            status_file: "watch-status.json".to_owned(),
        }
    }
}

impl WatchConfig {
    /// Statusfilens sökväg, eller `None` om den är avstängd.
    pub fn status_path(&self, state_dir: &Path) -> Option<PathBuf> {
        if self.status_file.is_empty() {
            return None;
        }
        let p = Path::new(&self.status_file);
        Some(if p.is_absolute() {
            p.to_path_buf()
        } else {
            state_dir.join(p)
        })
    }

    /// `full_reconcile_at` tolkad som (timme, minut); `None` för `off`.
    pub fn reconcile_time(&self) -> Result<Option<(u32, u32)>, String> {
        let s = self.full_reconcile_at.trim();
        if s.eq_ignore_ascii_case("off") {
            return Ok(None);
        }
        let parsed = s.split_once(':').and_then(|(h, m)| {
            let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
            (h < 24 && m < 60 && s.len() == 5).then_some((h, m))
        });
        parsed
            .map(Some)
            .ok_or_else(|| format!("must be HH:MM (00:00-23:59) or off, got `{s}`"))
    }
}

/// Överstyrningar från CLI och miljövariabler. `None`/`false` betyder "ändra inte".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Overrides {
    /// `--source-url-base` / `DOCMIRROR_SOURCE_URL_BASE`.
    pub source_url_base: Option<String>,
    /// `--include-hidden`.
    pub include_hidden: bool,
    /// `--workers N`.
    pub workers: Option<usize>,
    /// `--model 500m|2b`.
    pub model: Option<VlmModel>,
    /// `--no-svg` / `DOCMIRROR_NO_SVG`.
    pub no_svg: bool,
    /// `--no-vlm` / `DOCMIRROR_NO_VLM`.
    pub no_vlm: bool,
    /// `--docling-backend rs|py` / `DOCMIRROR_DOCLING_BACKEND`.
    pub docling_backend: Option<DoclingBackend>,
    /// `--vlm-url` / `DOCMIRROR_VLM_URL` (WP10, t.ex. en fjärrmotor).
    pub vlm_url: Option<String>,
    /// `--svg-url` / `DOCMIRROR_SVG_URL` (WP10).
    pub svg_url: Option<String>,
    /// `--svg-timeout-secs` / `DOCMIRROR_SVG_TIMEOUT_SECS` (WP10; SVG på CPU tar minuter).
    pub svg_timeout_secs: Option<u64>,
    /// `DOCMIRROR_VLM_API_KEY` (bara miljön, aldrig en flagga: syns då i `ps`).
    pub vlm_api_key: Option<Secret>,
    /// `DOCMIRROR_SVG_API_KEY` (bara miljön).
    pub svg_api_key: Option<Secret>,
    /// `--model-gate none|vllm-sleep` / `DOCMIRROR_MODEL_GATE` (WP11.2): backend för
    /// både `[vlm.gate]` och `[svg.gate]`.
    pub model_gate: Option<GateBackend>,
}

impl Config {
    /// Parsar TOML-text. `origin` används bara i felmeddelanden.
    pub fn from_toml_str(text: &str, origin: &Path) -> Result<Self, ConfigError> {
        toml::from_str(text).map_err(|source| ConfigError::Parse {
            path: origin.to_path_buf(),
            source: Box::new(source),
        })
    }

    /// Läser en konfigurationsfil.
    pub fn from_file(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_toml_str(&text, path)
    }

    /// Läser konfigurationen. Med en uttrycklig sökväg måste filen finnas. Utan sökväg
    /// läses [`DEFAULT_CONFIG_PATH`] om den finns, annars används standardvärden.
    pub fn load(explicit: Option<&Path>) -> Result<(Self, ConfigSource), ConfigError> {
        match explicit {
            Some(path) => Ok((
                Self::from_file(path)?,
                ConfigSource::File(path.to_path_buf()),
            )),
            None => {
                let default = Path::new(DEFAULT_CONFIG_PATH);
                if default.is_file() {
                    Ok((
                        Self::from_file(default)?,
                        ConfigSource::File(default.to_path_buf()),
                    ))
                } else {
                    Ok((Self::default(), ConfigSource::Defaults))
                }
            }
        }
    }

    /// Lägger på överstyrningar från CLI/miljö.
    pub fn apply_overrides(&mut self, overrides: &Overrides) {
        if let Some(base) = overrides
            .source_url_base
            .as_deref()
            .filter(|b| !b.is_empty())
        {
            self.source_url_base = Some(base.to_owned());
        }
        if overrides.include_hidden {
            self.include_hidden = true;
        }
        if let Some(workers) = overrides.workers {
            self.workers = workers;
        }
        if let Some(model) = overrides.model {
            self.vlm.model = model;
        }
        if overrides.no_svg {
            self.svg.enabled = false;
        }
        if overrides.no_vlm {
            self.vlm.enabled = false;
        }
        if let Some(backend) = overrides.docling_backend {
            self.docling.backend = backend;
        }
        if let Some(url) = overrides.vlm_url.as_deref().filter(|u| !u.is_empty()) {
            self.vlm.url = url.to_owned();
        }
        if let Some(url) = overrides.svg_url.as_deref().filter(|u| !u.is_empty()) {
            self.svg.url = url.to_owned();
        }
        if let Some(secs) = overrides.svg_timeout_secs {
            self.svg.timeout_secs = secs;
        }
        if let Some(key) = &overrides.vlm_api_key {
            self.vlm.api_key = Some(key.clone());
        }
        if let Some(key) = &overrides.svg_api_key {
            self.svg.api_key = Some(key.clone());
        }
        if let Some(backend) = overrides.model_gate {
            self.vlm.gate.backend = backend;
            self.svg.gate.backend = backend;
        }
    }

    /// Kontrollerar att värdena är rimliga.
    pub fn validate(&self) -> Result<(), ConfigError> {
        fn invalid(key: &'static str, reason: impl Into<String>) -> ConfigError {
            ConfigError::Invalid {
                key,
                reason: reason.into(),
            }
        }
        fn http_url(key: &'static str, url: &str) -> Result<(), ConfigError> {
            if url.starts_with("http://") || url.starts_with("https://") {
                Ok(())
            } else {
                Err(invalid(key, format!("must be an http(s) URL, got `{url}`")))
            }
        }
        fn positive(key: &'static str, value: u64) -> Result<(), ConfigError> {
            if value == 0 {
                Err(invalid(key, "must be greater than 0"))
            } else {
                Ok(())
            }
        }
        fn temperature(key: &'static str, value: f64) -> Result<(), ConfigError> {
            if (0.0..=2.0).contains(&value) {
                Ok(())
            } else {
                Err(invalid(
                    key,
                    format!("must be within 0.0..=2.0, got {value}"),
                ))
            }
        }
        fn ratio(key: &'static str, value: f64) -> Result<(), ConfigError> {
            if (0.0..=1.0).contains(&value) {
                Ok(())
            } else {
                Err(invalid(
                    key,
                    format!("must be within 0.0..=1.0, got {value}"),
                ))
            }
        }

        if let Some(base) = &self.source_url_base {
            let ok = ["file://", "http://", "https://", "\\\\"]
                .iter()
                .any(|prefix| base.starts_with(prefix));
            if !ok {
                return Err(invalid(
                    "source_url_base",
                    format!("must start with file://, http(s):// or \\\\ (UNC), got `{base}`"),
                ));
            }
        }
        if self.ignore_marker.is_empty() || self.ignore_marker.contains('/') {
            return Err(invalid(
                "ignore_marker",
                "must be a plain, non-empty file name",
            ));
        }
        positive("workers", self.workers as u64)?;
        positive("checkpoint_interval", self.checkpoint_interval as u64)?;
        positive("max_file_size", self.max_file_size)?;
        positive(
            "docling.max_response_bytes",
            self.docling.max_response_bytes,
        )?;

        ratio(
            "images.classification.min_confidence",
            self.images.classification.min_confidence,
        )?;
        ratio(
            "images.classification.diagram_min_flat_ratio",
            self.images.classification.diagram_min_flat_ratio,
        )?;

        positive("http.connect_timeout_secs", self.http.connect_timeout_secs)?;
        if self.http.backoff_initial_ms > self.http.backoff_max_ms {
            return Err(invalid(
                "http.backoff_initial_ms",
                "must not exceed http.backoff_max_ms",
            ));
        }

        http_url("docling.url", &self.docling.url)?;
        positive("docling.timeout_secs", self.docling.timeout_secs)?;
        positive(
            "docling.document_timeout_secs",
            self.docling.document_timeout_secs,
        )?;
        positive(
            "docling.max_concurrency",
            self.docling.max_concurrency as u64,
        )?;
        if self.docling.ocr_engine.is_empty() {
            return Err(invalid("docling.ocr_engine", "must not be empty"));
        }
        if self.docling.ocr_lang.is_empty() {
            return Err(invalid("docling.ocr_lang", "must not be empty"));
        }

        if self
            .http
            .extra_ca_file
            .as_ref()
            .is_some_and(|p| p.as_os_str().is_empty())
        {
            return Err(invalid(
                "http.extra_ca_file",
                "must not be empty (omit the key instead)",
            ));
        }
        for (key, secret) in [
            ("vlm.api_key", &self.vlm.api_key),
            ("svg.api_key", &self.svg.api_key),
        ] {
            if secret
                .as_ref()
                .is_some_and(|s| s.expose().trim().is_empty())
            {
                return Err(invalid(key, "must not be empty (omit the key instead)"));
            }
        }

        http_url("vlm.url", &self.vlm.url)?;
        temperature("vlm.temperature", self.vlm.temperature)?;
        positive("vlm.max_tokens", u64::from(self.vlm.max_tokens))?;
        positive("vlm.timeout_secs", self.vlm.timeout_secs)?;
        positive("vlm.max_concurrency", self.vlm.max_concurrency as u64)?;

        http_url("svg.url", &self.svg.url)?;
        if self.svg.model.is_empty() {
            return Err(invalid("svg.model", "must not be empty"));
        }
        temperature("svg.temperature", self.svg.temperature)?;
        temperature("svg.retry_temperature", self.svg.retry_temperature)?;
        positive("svg.max_tokens", u64::from(self.svg.max_tokens))?;
        positive("svg.max_svg_bytes", self.svg.max_svg_bytes)?;
        positive("svg.timeout_secs", self.svg.timeout_secs)?;
        positive("svg.max_concurrency", self.svg.max_concurrency as u64)?;
        positive(
            "vlm.gate.wake_timeout_secs",
            self.vlm.gate.wake_timeout_secs,
        )?;
        positive(
            "svg.gate.wake_timeout_secs",
            self.svg.gate.wake_timeout_secs,
        )?;

        positive("watch.poll_interval_secs", self.watch.poll_interval_secs)?;
        positive("watch.event_debounce_ms", self.watch.event_debounce_ms)?;
        ratio("watch.max_delete_ratio", self.watch.max_delete_ratio)?;
        self.watch
            .reconcile_time()
            .map_err(|r| invalid("watch.full_reconcile_at", r))?;
        Ok(())
    }

    /// Om fin väg faktiskt ska användas (bara 500M har den).
    pub fn effective_fine_route(&self) -> bool {
        self.vlm.fine_route && self.vlm.model.has_fine_route()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exempelfilen i projektroten ska motsvara standardvärdena exakt.
    const EXAMPLE: &str = include_str!("../../../config.toml");

    fn parse(text: &str) -> Result<Config, ConfigError> {
        Config::from_toml_str(text, Path::new("test.toml"))
    }

    #[test]
    fn defaults_match_spec() {
        let c = Config::default();
        assert_eq!(c.source_url_base, None);
        assert!(c.case_insensitive_target);
        assert!(!c.include_hidden);
        assert!(!c.follow_symlinks);
        assert_eq!(c.temp_file_patterns, ["~$*", ".~lock.*#", "*.tmp"]);
        assert_eq!(c.ignore_marker, ".docmirror-ignore");
        assert_eq!(c.checkpoint_interval, 50);
        assert_eq!(c.state_dir, PathBuf::from("/state"));
        assert_eq!(c.images.min_side_px, 32);
        assert_eq!(c.docling.backend, DoclingBackend::Rs);
        assert_eq!(c.docling.ocr_engine, "tesseract");
        assert_eq!(c.docling.ocr_lang, "swe");
        assert_eq!(c.vlm.model, VlmModel::M500);
        assert!(c.vlm.fine_route);
        assert!(c.effective_fine_route());
        assert_eq!(c.svg.temperature, 0.0);
        assert_eq!(c.svg.max_tokens, 30_000);
        c.validate().unwrap();
    }

    #[test]
    fn empty_file_gives_defaults() {
        assert_eq!(parse("").unwrap(), Config::default());
    }

    #[test]
    fn example_config_matches_defaults() {
        assert_eq!(parse(EXAMPLE).unwrap(), Config::default());
    }

    #[test]
    fn partial_file_keeps_other_defaults() {
        let c = parse(
            r#"
            source_url_base = "file://filserver.example/projekt/"
            [docling]
            backend = "py"
            [vlm]
            model = "2b"
            [svg]
            temperature = 0.3
            "#,
        )
        .unwrap();
        assert_eq!(
            c.source_url_base.as_deref(),
            Some("file://filserver.example/projekt/")
        );
        assert_eq!(c.docling.backend, DoclingBackend::Py);
        assert_eq!(c.docling.ocr_lang, "swe");
        assert_eq!(c.vlm.model, VlmModel::B2);
        assert!(!c.effective_fine_route(), "2B has no fine route");
        assert_eq!(c.svg.temperature, 0.3);
        assert_eq!(c.svg.max_tokens, 30_000);
        c.validate().unwrap();
    }

    #[test]
    fn unknown_key_is_rejected() {
        let err = parse("[svg]\ntemprature = 0.1\n").unwrap_err();
        assert!(matches!(err, ConfigError::Parse { .. }), "{err}");
    }

    #[test]
    fn invalid_enum_is_rejected() {
        assert!(parse("[vlm]\nmodel = \"7b\"\n").is_err());
        assert!(parse("[docling]\nbackend = \"java\"\n").is_err());
    }

    #[test]
    fn overrides_take_precedence() {
        let mut c = parse("workers = 2\n[vlm]\nmodel = \"2b\"\n").unwrap();
        c.apply_overrides(&Overrides {
            source_url_base: Some("https://gitea.example/p/".to_owned()),
            include_hidden: true,
            workers: Some(8),
            model: Some(VlmModel::M500),
            no_svg: true,
            no_vlm: true,
            docling_backend: Some(DoclingBackend::Py),
            vlm_url: Some("https://vlm.example/v1".to_owned()),
            svg_url: Some("https://svg.example/v1".to_owned()),
            svg_timeout_secs: Some(7200),
            vlm_api_key: Secret::new("vlm-key"),
            svg_api_key: Secret::new("svg-key"),
            model_gate: None,
        });
        assert_eq!(c.vlm.url, "https://vlm.example/v1");
        assert_eq!(c.svg.url, "https://svg.example/v1");
        assert_eq!(c.svg.timeout_secs, 7200);
        assert_eq!(c.vlm.api_key.as_ref().map(Secret::expose), Some("vlm-key"));
        assert_eq!(c.svg.api_key.as_ref().map(Secret::expose), Some("svg-key"));
        assert_eq!(
            c.source_url_base.as_deref(),
            Some("https://gitea.example/p/")
        );
        assert!(c.include_hidden);
        assert_eq!(c.workers, 8);
        assert_eq!(c.vlm.model, VlmModel::M500);
        assert!(!c.svg.enabled);
        assert!(!c.vlm.enabled);
        assert_eq!(c.docling.backend, DoclingBackend::Py);
    }

    #[test]
    fn empty_overrides_change_nothing() {
        let mut c = parse("workers = 2\n").unwrap();
        let before = c.clone();
        c.apply_overrides(&Overrides {
            source_url_base: Some(String::new()),
            ..Overrides::default()
        });
        assert_eq!(c, before);
    }

    #[test]
    fn validation_rejects_bad_values() {
        let cases = [
            "workers = 0",
            "checkpoint_interval = 0",
            "source_url_base = \"ftp://x/\"",
            "[svg]\ntemperature = 3.0",
            "[svg]\nmax_svg_bytes = 0",
            "[docling]\nurl = \"docling:5001\"",
            "[docling]\nocr_lang = \"\"",
            "[images.classification]\nmin_confidence = 1.5",
            "[watch]\npoll_interval_secs = 0",
            "[watch]\nmax_delete_ratio = 1.5",
            "[watch]\nfull_reconcile_at = \"25:00\"",
            "[watch]\nfull_reconcile_at = \"3:00\"",
        ];
        for case in cases {
            let c = parse(case).unwrap();
            assert!(c.validate().is_err(), "should be invalid: {case}");
        }
    }

    #[test]
    fn wp10_api_keys_are_never_shown() {
        let c = parse(
            "[http]\nextra_ca_file = \"/certs/ca.pem\"\n[vlm]\napi_key = \"hemlig-vlm\"\n[svg]\napi_key = \"hemlig-svg\"\n",
        )
        .unwrap();
        c.validate().unwrap();
        assert_eq!(
            c.http.extra_ca_file.as_deref(),
            Some(Path::new("/certs/ca.pem"))
        );
        assert_eq!(c.vlm.api_key.as_ref().unwrap().expose(), "hemlig-vlm");
        let debug = format!("{c:?}");
        assert!(!debug.contains("hemlig"), "{debug}");
        assert!(debug.contains("Secret(***)"), "{debug}");
        let json = serde_json::to_string(&c).unwrap();
        assert!(!json.contains("hemlig"), "{json}");
        assert_eq!(Secret::new("  "), None);
        assert_eq!(Secret::new(" k ").unwrap().expose(), "k");
        for bad in [
            "[vlm]\napi_key = \"\"",
            "[svg]\napi_key = \" \"",
            "[http]\nextra_ca_file = \"\"",
        ] {
            assert!(parse(bad).unwrap().validate().is_err(), "{bad}");
        }
    }

    #[test]
    fn wp11_watch_config() {
        let c = Config::default();
        assert_eq!(c.watch.poll_interval_secs, 60);
        assert_eq!(c.watch.settle_secs, 10);
        assert_eq!(c.watch.events, EventsMode::Auto);
        assert_eq!(c.watch.reconcile_time().unwrap(), Some((3, 0)));
        assert_eq!(
            c.watch.status_path(Path::new("/state")),
            Some(PathBuf::from("/state/watch-status.json"))
        );
        let c =
            parse("[watch]\nevents = \"off\"\nfull_reconcile_at = \"off\"\nstatus_file = \"\"\n")
                .unwrap();
        c.validate().unwrap();
        assert_eq!(c.watch.events, EventsMode::Off);
        assert_eq!(c.watch.reconcile_time().unwrap(), None);
        assert_eq!(c.watch.status_path(Path::new("/state")), None);
        assert!(parse("[watch]\nevents = \"inotify\"\n").is_err());
    }

    #[test]
    fn unc_source_url_base_is_valid() {
        let c = parse(r#"source_url_base = '\\filserver\projekt\'"#).unwrap();
        c.validate().unwrap();
    }

    #[test]
    fn missing_explicit_file_is_an_error() {
        let err = Config::load(Some(Path::new("/nonexistent/docmirror.toml"))).unwrap_err();
        assert!(matches!(err, ConfigError::Read { .. }));
    }

    #[test]
    fn load_reads_explicit_file() {
        let path = std::env::temp_dir().join(format!("docmirror-cfg-{}.toml", std::process::id()));
        std::fs::write(&path, "workers = 3\n").unwrap();
        let (c, source) = Config::load(Some(&path)).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(c.workers, 3);
        assert_eq!(source, ConfigSource::File(path));
    }

    #[test]
    fn model_metadata() {
        assert_eq!(
            VlmModel::M500.repo_id(),
            "ibm-granite/granite-docling-v2-500m"
        );
        assert_eq!(VlmModel::B2.repo_id(), "ibm-granite/granite-docling-v2-2b");
        assert!(VlmModel::M500.repo_id().contains("granite-docling-v2"));
        assert_eq!(VlmModel::M500.revision().len(), 40);
        assert_eq!(VlmModel::B2.revision().len(), 40);
    }

    #[test]
    fn wp11_gate_config_and_override() {
        let c = parse("[vlm.gate]\nbackend = \"vllm-sleep\"\nidle_secs = 30\n").unwrap();
        assert_eq!(c.vlm.gate.backend, GateBackend::VllmSleep);
        assert_eq!(c.vlm.gate.idle_secs, 30);
        assert_eq!(c.vlm.gate.wake_timeout_secs, 120);
        assert_eq!(c.svg.gate.backend, GateBackend::None);
        assert!(parse("[svg.gate]\nbackend = \"svcctl\"\n").is_err());
        assert!(
            parse("[svg.gate]\nwake_timeout_secs = 0\n")
                .unwrap()
                .validate()
                .is_err()
        );

        let mut c = Config::default();
        c.apply_overrides(&Overrides {
            model_gate: Some(GateBackend::VllmSleep),
            ..Overrides::default()
        });
        assert_eq!(c.vlm.gate.backend, GateBackend::VllmSleep);
        assert_eq!(c.svg.gate.backend, GateBackend::VllmSleep);
    }
}
