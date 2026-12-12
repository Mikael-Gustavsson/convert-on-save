//! `docmirror convert SRC DST`: hela körningen (FR-02, FR-15–17, FR-20).
//!
//! Ordning:
//!
//! 1. `SRC` tolkas (sökväg eller `file://`), reserverade namn i `SRC`-roten kontrolleras
//!    (FR-18; undantagna namn räknas inte) innan något skrivs. Placeringen av `SRC`,
//!    `DST` och `state_dir` kontrolleras mot de kanoniska sökvägarna ([`check_layout`]).
//! 2. Indexet öppnas (`_index.jsonl` + journalen i `state_dir`; en journal som hör till
//!    ett annat `DST` avvisas), avstämningen planeras och utförs (temporärfiler och
//!    föräldralösa assets bort).
//! 3. Crawl och målsökvägar med kollisionshantering (`paths::plan_targets`).
//! 4. Beslut per fil: oförändrad om `doc`-posten har samma storlek och mtime (snabb väg,
//!    mtime med nanosekunder; inte för filer ändrade inom 2 s före crawlningen) eller
//!    samma SHA-256 (långsam väg; då uppdateras bara postens mtime), annars konvertering.
//!    `--force`, ändrad/saknad `.md`, ändrad målsökväg, tidigare `failed` och
//!    `needs_retry` ger alltid konvertering.
//! 5. Utdata för undantagna källor (`exclude`, `.docmirror-ignore`) tas alltid bort;
//!    för försvunna källor bara med `--prune`, och aldrig för källor under en katalog som
//!    inte kunde läsas.
//! 6. Konvertering med `--workers` samtidiga uppgifter (tokio): routning, konverterare,
//!    omroutning (skannat → VLM), bildflöde och rendering. Huvudloopen journalför först
//!    dokumentets assets, skriver sedan `.md` atomiskt och journalför sist `doc`-posten.
//!    Kontrollpunkt var `checkpoint_interval`:e fil och vid slutet.
//! 7. Assets utan referenser tas bort med `--prune`, och alltid om de bara användes av
//!    undantagna dokument eller om filen saknas.
//!
//! Ett fel i en fil ger status `failed` (med orsak i frontmatter och en förklarande rad
//! i `.md`) och körningen fortsätter. Kan själva `.md` inte skrivas (för långt namn,
//! ogiltigt tecken i målsystemet, en fil i vägen) listas filen som misslyckad, ingen
//! `doc`-post skrivs och filen försöks igen nästa körning. Fel som gör `DST`, indexet
//! eller journalen oanvändbara avbryter körningen ([`PipelineError`]); kontrollpunkt
//! skrivs då om det går.
//!
//! SIGTERM/SIGINT (granskningsfix 9): inga nya filer schemaläggs, pågående får
//! `shutdown_grace_secs` på sig, sedan kontrollpunkt och [`Summary::interrupted`]
//! (slutkod 130).
//!
//! Med `--dry-run` läses `SRC`, `DST` och journalen, men inget skrivs; planen returneras
//! i [`Summary::plan`].

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::future::{Future, poll_fn};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::pin::{Pin, pin};
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::{Duration, Instant, SystemTime};

use serde::Serialize;
use thiserror::Error;
use tokio::task::JoinSet;

use crate::config::Config;
use crate::converters::ConvertError;
use crate::converters::{ConvertOptions, ConverterRegistry, SourceFile};
use crate::crawler::{self, CrawlEntry, CrawlError, CrawlStats, Filters};
use crate::fsio;
use crate::images::{
    AssetLookup, ImageContext, ImageError, ImageProcessor, ImageStatus, ProcessedImage,
};
use crate::index::{
    AssetMode, AssetRecord, DocRecord, DocStatus, Id, Index, IndexError, IndexStore, Journal,
    JournalOp, OpenOptions, format_mtime, format_timestamp, journal_replay_allowed, reconcile,
};
use crate::model::{ConvertedDocument, Route};
use crate::paths::{self, ASSETS_DIR, MD_EXTENSION, PathError, TargetPath};
use crate::router::{self, RoutePolicy};
use crate::writer::{self, DocMeta, RenderedImage};

/// Fel som avbryter hela körningen.
#[derive(Debug, Error)]
pub enum PipelineError {
    /// Fel i `SRC`-sökvägen eller reserverat namn.
    #[error(transparent)]
    Path(#[from] PathError),
    /// `SRC` är ingen katalog.
    #[error("source root {0} is not a directory")]
    SourceNotDir(PathBuf),
    /// Felaktig placering av `DST` eller `state_dir`.
    #[error("{0}")]
    Layout(String),
    /// Crawlfel.
    #[error(transparent)]
    Crawl(#[from] CrawlError),
    /// Index- eller journalfel.
    #[error(transparent)]
    Index(#[from] IndexError),
    /// Skrivfel för en asset.
    #[error(transparent)]
    Image(#[from] ImageError),
    /// I/O-fel i `DST` eller `state_dir`.
    #[error("I/O error on {path}: {source}")]
    Io {
        /// Sökvägen.
        path: PathBuf,
        /// Underliggande fel.
        source: io::Error,
    },
    /// Kunde inte generera id.
    #[error("cannot generate id: {0}")]
    Id(String),
    /// Tokio-körtiden kunde inte startas.
    #[error("cannot start async runtime: {0}")]
    Runtime(io::Error),
    /// En konverteringstjänst svarar inte (kontroll före första konverteringen).
    #[error("{0}")]
    Unavailable(String),
}

fn io_err(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> PipelineError {
    let path = path.into();
    move |source| PipelineError::Io { path, source }
}

/// Spärr mot massborttagning (WP11, `docmirror watch`): ett pass med `prune` som skulle
/// ta bort fler än `max(floor, max_ratio × antal doc-poster)` dokument, eller där `SRC`
/// är tomt medan indexet har dokument (avmonterad eller tom disk), tar inte bort något
/// försvunnet. Undantagna källor (`exclude`, markörfil) tas fortfarande bort.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeleteGuard {
    /// Största andel av doc-posterna som ett pass får ta bort (0–1).
    pub max_ratio: f64,
    /// Så här många borttagningar per pass tillåts alltid, oavsett andel.
    pub floor: usize,
}

impl DeleteGuard {
    /// Orsaken till att borttagningen spärras, eller `None` om den är tillåten.
    /// `remove` är antalet försvunna dokument (och `.md` utan post) som passet skulle ta
    /// bort, `docs` antalet doc-poster i indexet och `found` antalet filer i crawlningen.
    pub fn check(&self, remove: usize, docs: usize, found: usize) -> Option<String> {
        if remove == 0 {
            return None;
        }
        if found == 0 && docs > 0 {
            return Some(format!(
                "source tree is empty but the index has {docs} documents (unmounted or emptied source?)"
            ));
        }
        let allowed = (self.max_ratio * docs as f64).floor() as usize;
        if remove > self.floor && remove > allowed {
            return Some(format!(
                "pass would remove {remove} of {docs} documents (more than max_delete_ratio {} and max_delete_floor {})",
                self.max_ratio, self.floor
            ));
        }
        None
    }
}

/// Flaggor för en körning.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunOptions {
    /// `SRC` som angiven på kommandoraden (sökväg eller `file://`-URL).
    pub src: String,
    /// `DST`.
    pub dst: PathBuf,
    /// Skriv ingenting, visa bara planen.
    pub dry_run: bool,
    /// Konvertera och skriv om alla `.md`.
    pub force: bool,
    /// Generera om SVG (vidarebefordras till bildflödet).
    pub force_svg: bool,
    /// Ta bort utdata för källor som inte längre finns och assets utan referenser.
    pub prune: bool,
    /// Kasta en journal i `state_dir` som hör till ett annat `DST` (`--discard-journal`)
    /// i stället för att avbryta (granskningsfix 4).
    pub discard_journal: bool,
    /// Settle-tid (WP11): filer vars mtime är yngre än så här (eller ligger i framtiden
    /// inom samma marginal) konverteras inte i det här passet. De räknas som
    /// [`Summary::deferred`], behåller sin gamla utdata och räknas inte som försvunna.
    pub min_age: Option<Duration>,
    /// Hoppa över den snabba vägen (storlek + mtime) och jämför SHA-256 för alla filer
    /// (full avstämning i `watch`).
    pub verify_hashes: bool,
    /// Spärr mot massborttagning (bara med `prune`).
    pub delete_guard: Option<DeleteGuard>,
    /// Anroparen har redan en körlogg (`watch`: en per dygn); ingen `run-*.jsonl` skapas.
    pub external_log: bool,
}

/// Konverterare och bildflöde.
#[derive(Clone)]
pub struct Services {
    /// Konverterare per väg.
    pub converters: ConverterRegistry,
    /// Bildflödet.
    pub images: Arc<dyn ImageProcessor>,
}

/// En fil som misslyckades.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FailedFile {
    /// Källsökvägen.
    pub source_path: String,
    /// Orsak.
    pub reason: String,
}

/// Sammanfattning av en körning.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Summary {
    /// Torrkörning (inget skrevs).
    pub dry_run: bool,
    /// Filer som hittades av crawlningen.
    pub files: usize,
    /// Konverterade (eller vid torrkörning: planerade) filer.
    pub converted: usize,
    /// Oförändrade filer som inte konverterades.
    pub unchanged: usize,
    /// Filer som är yngre än settle-tiden ([`RunOptions::min_age`]) och väntar till ett
    /// senare pass.
    pub deferred: usize,
    /// Tid tills den första uppskjutna filen är gammal nog (sekunder), om någon fil
    /// sköts upp.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deferred_retry_secs: Option<f64>,
    /// Orsaken när spärren mot massborttagning stoppade borttagningen i passet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delete_guard: Option<String>,
    /// Konverterade filer per status (`ok`, `partial`, `unsupported`, `failed`).
    pub by_status: BTreeMap<String, usize>,
    /// Överhoppade: dolda filer/kataloger.
    pub skipped_hidden: usize,
    /// Överhoppade: temporära filer.
    pub skipped_temp: usize,
    /// Överhoppade: symlänkar.
    pub skipped_symlinks: usize,
    /// Överhoppade: oläsbara poster.
    pub skipped_unreadable: usize,
    /// Undantagna filer/kataloger (`exclude`).
    pub excluded: usize,
    /// Kataloger med `.docmirror-ignore`.
    pub ignored_dirs: usize,
    /// Namnkollisioner som fick suffix.
    pub collisions: usize,
    /// Dokument vars utdata togs bort (undantag eller `--prune`).
    pub removed_docs: usize,
    /// Försvunna källor vars utdata behölls (ingen `--prune`).
    pub vanished_kept: usize,
    /// Assets som togs bort.
    pub removed_assets: usize,
    /// Sidor (och presentationsbilder) i konverterade dokument.
    pub pages: u64,
    /// Bilder som lagrades eller återanvändes.
    pub images: u64,
    /// Bilder som återanvände ett befintligt asset.
    pub reused_assets: u64,
    /// Nya assets.
    pub new_assets: u64,
    /// Överhoppade bilder (under tröskeln).
    pub images_skipped: u64,
    /// Bilder som inte kunde lagras.
    pub images_failed: u64,
    /// Diagram som inte kunde vektoriseras och lagrades som raster (`vector_failed`).
    pub images_vector_failed: u64,
    /// Total tid i sekunder.
    pub elapsed_secs: f64,
    /// Sidor per sekund.
    pub pages_per_sec: f64,
    /// Bilder per sekund.
    pub images_per_sec: f64,
    /// Misslyckade filer.
    pub failed: Vec<FailedFile>,
    /// Kataloger och poster i `SRC` som inte kunde läsas (relativt `SRC`, `""` = roten).
    /// Utdata under dem skyddades i körningen (granskningsfix 8).
    pub unreadable: Vec<String>,
    /// Körningen avbröts av en signal (namnet); slutkod 130 (granskningsfix 9).
    pub interrupted: Option<String>,
    /// Körloggen.
    pub log_file: Option<PathBuf>,
    /// Planen (bara vid torrkörning): en rad per åtgärd.
    pub plan: Vec<String>,
    /// Resultat per konverterat dokument, i den ordning de blev klara (för
    /// `docmirror evaluate`). Ingår inte i den utskrivna sammanfattningen och skrivs
    /// aldrig till index eller `.md`.
    #[serde(skip)]
    pub documents: Vec<DocResult>,
}

/// Resultatet för ett konverterat dokument, med tidsåtgång (för utvärderingen).
#[derive(Debug, Clone, PartialEq)]
pub struct DocResult {
    /// Källsökvägen.
    pub source_path: String,
    /// Filtyp.
    pub filetype: String,
    /// Konverteringsväg (`native`/`vlm`; `None` för `unsupported`).
    pub route: Option<String>,
    /// Status.
    pub status: DocStatus,
    /// Sidor (och presentationsbilder).
    pub pages: u64,
    /// Bilder som lagrades eller återanvändes.
    pub images: u64,
    /// Tid för dokumentet (konvertering, bildflöde och skrivning) i sekunder, mätt i
    /// uppgiften; samtidiga dokument räknas var för sig.
    pub elapsed_secs: f64,
}

impl Summary {
    /// Processens slutkod: 0 utan fel, 2 om någon fil misslyckades, 130 om körningen
    /// avbröts av SIGTERM/SIGINT.
    pub fn exit_code(&self) -> u8 {
        if self.interrupted.is_some() {
            130
        } else if self.failed.is_empty() {
            0
        } else {
            2
        }
    }

    /// Läsbar sammanfattning (flera rader).
    pub fn to_human(&self) -> String {
        let mut s = String::new();
        if self.dry_run {
            s.push_str("DRY RUN: nothing was written\n");
            for line in &self.plan {
                s.push_str(line);
                s.push('\n');
            }
        }
        let status = self
            .by_status
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(" ");
        s.push_str(&format!(
            "files: {} | converted: {} ({status}) | unchanged: {}\n",
            self.files, self.converted, self.unchanged
        ));
        if self.deferred > 0 {
            s.push_str(&format!(
                "deferred (younger than settle time): {}\n",
                self.deferred
            ));
        }
        if let Some(reason) = &self.delete_guard {
            s.push_str(&format!("removal blocked by delete guard: {reason}\n"));
        }
        s.push_str(&format!(
            "skipped: hidden={} temp={} symlinks={} unreadable={} | excluded: {} | ignored dirs: {} | collisions: {}\n",
            self.skipped_hidden,
            self.skipped_temp,
            self.skipped_symlinks,
            self.skipped_unreadable,
            self.excluded,
            self.ignored_dirs,
            self.collisions
        ));
        s.push_str(&format!(
            "removed docs: {} | vanished (kept): {} | removed assets: {}\n",
            self.removed_docs, self.vanished_kept, self.removed_assets
        ));
        s.push_str(&format!(
            "images: {} (new {}, reused {}, skipped {}, failed {}, vector failed {}) | pages: {}\n",
            self.images,
            self.new_assets,
            self.reused_assets,
            self.images_skipped,
            self.images_failed,
            self.images_vector_failed,
            self.pages
        ));
        s.push_str(&format!(
            "time: {:.2} s | {:.2} pages/s | {:.2} images/s\n",
            self.elapsed_secs, self.pages_per_sec, self.images_per_sec
        ));
        if !self.failed.is_empty() {
            s.push_str(&format!("failed files ({}):\n", self.failed.len()));
            for f in &self.failed {
                s.push_str(&format!("  {}: {}\n", f.source_path, f.reason));
            }
        }
        if !self.unreadable.is_empty() {
            s.push_str(&format!(
                "warning: unreadable in source, output kept ({}):\n",
                self.unreadable.len()
            ));
            for u in &self.unreadable {
                let shown = if u.is_empty() { "." } else { u.as_str() };
                s.push_str(&format!("  {shown}\n"));
            }
        }
        if let Some(signal) = &self.interrupted {
            s.push_str(&format!(
                "interrupted by {signal}: remaining files are converted next run\n"
            ));
        }
        if let Some(log) = &self.log_file {
            s.push_str(&format!("log: {}\n", log.display()));
        }
        s
    }
}

/// Kör `convert` i en egen tokio-körtid (flertrådad).
pub fn run_blocking(
    opts: &RunOptions,
    config: &Config,
    services: &Services,
) -> Result<Summary, PipelineError> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(config.workers.clamp(1, 64))
        .enable_all()
        .build()
        .map_err(PipelineError::Runtime)?;
    rt.block_on(run(opts, config, services))
}

/// Väntar på SIGTERM eller SIGINT och ger signalens namn. Hanterarna installeras när
/// funktionen anropas (inom körtiden), så att en signal som kommer tidigt inte dödar
/// processen innan kontrollpunkten. Går de inte att installera väntar framtiden för
/// evigt (och processen avslutas som tidigare av signalen).
pub fn shutdown_signal() -> impl Future<Output = String> + Send + 'static {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let term = signal(SignalKind::terminate());
        let int = signal(SignalKind::interrupt());
        async move {
            match (term, int) {
                (Ok(mut term), Ok(mut int)) => {
                    poll_fn(|cx| {
                        if term.poll_recv(cx).is_ready() {
                            return Poll::Ready("SIGTERM".to_owned());
                        }
                        if int.poll_recv(cx).is_ready() {
                            return Poll::Ready("SIGINT".to_owned());
                        }
                        Poll::Pending
                    })
                    .await
                }
                (Err(e), _) | (_, Err(e)) => {
                    tracing::warn!(error = %e, "cannot install signal handlers; signals end the run without a checkpoint");
                    std::future::pending().await
                }
            }
        }
    }
    #[cfg(not(unix))]
    {
        async move {
            match tokio::signal::ctrl_c().await {
                Ok(()) => "Ctrl-C".to_owned(),
                Err(_) => std::future::pending().await,
            }
        }
    }
}

/// Varför en fil konverteras.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reason {
    New,
    Changed,
    Forced,
    Reconvert,
    Moved,
    Retry,
    NowSupported,
}

impl Reason {
    fn as_str(self) -> &'static str {
        match self {
            Reason::New => "new",
            Reason::Changed => "changed",
            Reason::Forced => "force",
            Reason::Reconvert => "output changed or missing",
            Reason::Moved => "target path changed",
            Reason::Retry => "retry after failure",
            Reason::NowSupported => "converter now available",
        }
    }
}

/// Omkonverteringsregeln för `unsupported`: ett dokument som blev `unsupported` utan
/// att någon riktig konverterare försökt (ingen `backend` i posten, t.ex. från en
/// platshållare eller en äldre version) konverteras om när routern nu väljer en väg
/// vars konverterare är tillgänglig ([`crate::converters::Converter::available`]).
/// Dokument som en riktig konverterare (t.ex. Docling med 422) har avvisat har
/// `backend` satt och konverteras bara om när källan ändras eller med `--force`.
fn now_supported(
    doc: &DocRecord,
    entry: &CrawlEntry,
    converters: &ConverterRegistry,
    config: &Config,
) -> bool {
    if doc.status != DocStatus::Unsupported
        || doc.backend.is_some()
        || entry.size > config.max_file_size
    {
        return false;
    }
    let head = read_head(&entry.abs_path).unwrap_or_default();
    let route = router::route_for(&entry.source_path, &head).route;
    route != Route::Unsupported && converters.get(route).available()
}

/// En fil som ska konverteras.
#[derive(Debug, Clone)]
struct Work {
    entry: CrawlEntry,
    target: TargetPath,
    id: Id,
    old_md: Option<String>,
    sha: Option<String>,
    reason: Reason,
}

/// Resultatet för en konverterad fil.
#[derive(Debug)]
struct Output {
    /// Posten; `md_sha256` sätts när `.md` har skrivits ([`commit`]).
    record: DocRecord,
    /// Den renderade `.md`.
    content: String,
    assets: Vec<AssetRecord>,
    old_md: Option<String>,
    pages: u64,
    images_stored: u64,
    images_reused: u64,
    images_skipped: u64,
    images_failed: u64,
    images_vector_failed: u64,
    /// Tid för dokumentet i sekunder (sätts när uppgiften är klar).
    elapsed_secs: f64,
}

/// Dedup-uppslagning: indexet vid start plus assets som skapats (eller genererats om)
/// under körningen. Det som skapats under körningen går före indexet.
struct RunAssets {
    base: Index,
    created: Mutex<Created>,
}

/// Assets som skapats under körningen.
#[derive(Default)]
struct Created {
    raster: HashMap<String, AssetRecord>,
    vector: HashMap<(String, String), AssetRecord>,
    ids: HashSet<Id>,
}

impl RunAssets {
    fn new(base: Index) -> Self {
        Self {
            base,
            created: Mutex::new(Created::default()),
        }
    }

    fn created(&self) -> std::sync::MutexGuard<'_, Created> {
        self.created.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl AssetLookup for RunAssets {
    fn find_raster(&self, image_sha256: &str) -> Option<AssetRecord> {
        if let Some(a) = self.created().raster.get(image_sha256) {
            return Some(a.clone());
        }
        self.base.find_raster_asset(image_sha256).cloned()
    }

    fn find_vector(&self, image_sha256: &str, svg_params: &str) -> Option<AssetRecord> {
        let key = (image_sha256.to_owned(), svg_params.to_owned());
        if let Some(a) = self.created().vector.get(&key) {
            return Some(a.clone());
        }
        self.base
            .find_vector_asset(image_sha256, svg_params)
            .cloned()
    }

    /// Linjär sökning i indexet; anropas bara när en SVG ändå ska genereras.
    fn find_vector_by_image(&self, image_sha256: &str) -> Option<AssetRecord> {
        self.base
            .assets()
            .find(|a| a.mode == AssetMode::Vector && a.image_sha256 == image_sha256)
            .cloned()
    }

    fn is_new(&self, id: &Id) -> bool {
        self.created().ids.contains(id)
    }

    fn remember(&self, asset: &AssetRecord) -> AssetRecord {
        let mut c = self.created();
        let canonical = match (&asset.mode, &asset.svg_params) {
            (AssetMode::Vector, Some(params)) => c
                .vector
                .entry((asset.image_sha256.clone(), params.clone()))
                .or_insert_with(|| asset.clone())
                .clone(),
            _ => c
                .raster
                .entry(asset.image_sha256.clone())
                .or_insert_with(|| asset.clone())
                .clone(),
        };
        c.ids.insert(canonical.key);
        canonical
    }

    /// Ett raster som blivit `vector_failed` (granskningsfix 10) gäller för resten av
    /// körningen. Id:t räknas inte som nytt (filen är densamma).
    fn replace(&self, asset: &AssetRecord) {
        if asset.mode == AssetMode::Raster {
            self.created()
                .raster
                .insert(asset.image_sha256.clone(), asset.clone());
        }
    }
}

/// Delat sammanhang för konverteringsuppgifterna.
struct TaskEnv {
    config: Config,
    services: Services,
    assets: RunAssets,
    dst: PathBuf,
    force_svg: bool,
}

/// Id:n för dokument: befintligt id ur indexet, annars ett nytt (ett per källsökväg).
#[derive(Default)]
struct IdAlloc {
    new: HashMap<String, Id>,
    error: Option<String>,
}

impl IdAlloc {
    fn get(&mut self, source_path: &str, index: &Index) -> Id {
        if let Some(d) = index.doc_by_source(source_path) {
            return d.key;
        }
        if let Some(id) = self.new.get(source_path) {
            return *id;
        }
        let id = loop {
            match Id::generate() {
                Ok(id) if index.contains_key(&id) => {}
                Ok(id) => break id,
                Err(e) => {
                    self.error = Some(e.to_string());
                    break Id::from_bits(0);
                }
            }
        };
        self.new.insert(source_path.to_owned(), id);
        id
    }
}

fn now() -> String {
    format_timestamp(SystemTime::now())
}

/// Kör `convert`; SIGTERM/SIGINT avbryter körningen ordnat ([`shutdown_signal`]).
pub async fn run(
    opts: &RunOptions,
    config: &Config,
    services: &Services,
) -> Result<Summary, PipelineError> {
    run_until(opts, config, services, shutdown_signal()).await
}

/// Kör `convert`. När `shutdown` blir klar (värdet är orsaken, t.ex. `SIGTERM`)
/// schemaläggs inga nya filer; pågående får `shutdown_grace_secs` på sig och avbryts
/// sedan. Därefter skrivs en kontrollpunkt och [`Summary::interrupted`] sätts.
///
/// Avbryts körningen av ett fel efter att indexet öppnats skrivs en kontrollpunkt om
/// det går, så att nästa körning inte behöver spela upp journalen.
pub async fn run_until(
    opts: &RunOptions,
    config: &Config,
    services: &Services,
    shutdown: impl Future<Output = String>,
) -> Result<Summary, PipelineError> {
    let mut slot: Option<IndexStore> = None;
    let result = run_inner(opts, config, services, shutdown, &mut slot).await;
    if let Err(e) = &result
        && let Some(store) = slot.as_mut()
    {
        tracing::error!(error = %e, "convert aborted by a fatal error");
        match store.checkpoint(&now()) {
            Ok(()) => tracing::info!("checkpoint written after fatal error"),
            Err(ce) => tracing::error!(error = %ce, "cannot write checkpoint after fatal error"),
        }
    }
    result
}

type Joined = Result<(tokio::task::Id, Result<Output, PipelineError>), tokio::task::JoinError>;

/// Händelser i huvudloopen.
enum Event {
    Shutdown(String),
    GraceOver,
    Joined(Option<Box<Joined>>),
}

async fn run_inner(
    opts: &RunOptions,
    config: &Config,
    services: &Services,
    shutdown: impl Future<Output = String>,
    slot: &mut Option<IndexStore>,
) -> Result<Summary, PipelineError> {
    let started = Instant::now();
    let mut shutdown = pin!(shutdown);
    let src = paths::parse_source_root(&opts.src)?;
    if !src.is_dir() {
        return Err(PipelineError::SourceNotDir(src));
    }
    // Reserverade namn räknas bara om de inte är undantagna (granskningsfix 15).
    let filters = Filters::from_config(config)?;
    let root_ignored = filters.dir_has_marker(&src);
    paths::check_reserved_in_src(&src, config.case_insensitive_target, |name| {
        root_ignored || filters.is_excluded(name)
    })?;
    check_layout(&src, &opts.dst, &config.state_dir)?;
    if config.source_url_base.is_none() {
        tracing::warn!("source_url_base is not set; source links use source_path");
    }

    let mut summary = Summary {
        dry_run: opts.dry_run,
        ..Summary::default()
    };

    // Index och avstämning.
    let mut _log_guard = None;
    let (index_view, rplan) = if opts.dry_run {
        let mut index = Index::load(&opts.dst)?;
        let journal = Journal::file_path(&config.state_dir);
        let read = Journal::read(&journal)?;
        if journal_replay_allowed(&index, &read, &journal, opts.discard_journal)? {
            for op in &read.ops {
                index.apply_replay(op)?;
            }
        }
        let rplan = reconcile::plan(&opts.dst, &index)?;
        (index, rplan)
    } else {
        fs::create_dir_all(&opts.dst).map_err(io_err(&opts.dst))?;
        if !opts.external_log {
            let logs = config.state_dir.join("logs");
            fs::create_dir_all(&logs).map_err(io_err(&logs))?;
            let stamp: String = now().chars().filter(|c| *c != '-' && *c != ':').collect();
            let log_path = logs.join(format!("run-{stamp}.jsonl"));
            let guard = crate::logging::start_run_log(&log_path).map_err(io_err(&log_path))?;
            summary.log_file = Some(log_path);
            _log_guard = Some(guard);
        }
        tracing::info!(src = %src.display(), dst = %opts.dst.display(), force = opts.force, prune = opts.prune, "convert started");

        let (store, report) = IndexStore::open_with(
            &opts.dst,
            &config.state_dir,
            OpenOptions {
                discard_foreign_journal: opts.discard_journal,
            },
        )?;
        let store = slot.insert(store);
        if report.replayed > 0 || report.torn_tail {
            tracing::warn!(
                replayed = report.replayed,
                torn_tail = report.torn_tail,
                "journal replayed (previous run was interrupted)"
            );
        }
        if report.discarded > 0 {
            tracing::warn!(
                discarded = report.discarded,
                "journal of another target discarded"
            );
        }
        let rplan = reconcile::plan(&opts.dst, store.index())?;
        let rrep = reconcile::apply(&opts.dst, &rplan)?;
        if rrep != reconcile::ReconcileReport::default() {
            tracing::warn!(
                temp_files = rrep.removed_temp_files,
                orphan_assets = rrep.removed_asset_files,
                dirs = rrep.removed_dirs,
                "reconciliation removed leftovers"
            );
        }
        for f in &rplan.foreign_files {
            tracing::warn!(path = %f.display(), "file outside the output contract in DST");
        }
        (store.index().clone(), rplan)
    };

    // Crawl och målsökvägar.
    let crawl_started = SystemTime::now();
    let crawl = crawler::crawl(&src, config)?;
    apply_crawl_stats(&mut summary, &crawl.stats);
    summary.files = crawl.entries.len();
    summary.unreadable = crawl.unreadable.clone();
    for u in &crawl.unreadable {
        tracing::warn!(
            path = u,
            "unreadable in source; its output in DST is kept this run"
        );
    }
    let by_source: HashMap<&str, &CrawlEntry> = crawl
        .entries
        .iter()
        .map(|e| (e.source_path.as_str(), e))
        .collect();

    let mut ids = IdAlloc::default();
    let sources: Vec<&str> = crawl
        .entries
        .iter()
        .map(|e| e.source_path.as_str())
        .collect();
    let targets = paths::plan_targets(&sources, config.case_insensitive_target, |sp| {
        ids.get(sp, &index_view)
    });
    summary.collisions = targets.iter().filter(|t| t.collides_with.is_some()).count();
    let planned = PlannedMd::new(
        targets.iter().map(|t| t.md.clone()),
        config.case_insensitive_target,
    );

    // Beslut per fil.
    let reconvert: HashSet<Id> = rplan.reconvert.iter().map(|(id, _)| *id).collect();
    let mut works = Vec::new();
    let mut touches = Vec::new();
    for target in targets {
        let Some(entry) = by_source.get(target.source_path.as_str()) else {
            continue;
        };
        let entry = (*entry).clone();
        let existing = index_view.doc_by_source(&target.source_path);
        let id = ids.get(&target.source_path, &index_view);
        if let Some(e) = &ids.error {
            return Err(PipelineError::Id(e.clone()));
        }
        // mtime med nanosekunder (granskningsfix 11). En fil som ändrats strax före
        // crawlningen kan ändras igen inom samma tidsstämpel: kontrollera alltid hashen.
        let mtime = format_mtime(entry.mtime);
        let unstable = entry
            .mtime
            .checked_add(UNSTABLE_WINDOW)
            .is_none_or(|t| t > crawl_started);
        let mut sha = None;
        // Settle-tid (WP11): en fil som fortfarande kan skrivas skjuts upp, såvida inte
        // posten redan stämmer exakt (då är den oförändrad).
        if let Some(retry) = opts
            .min_age
            .and_then(|min_age| settle_remaining(entry.mtime, crawl_started, min_age))
        {
            let same =
                existing.is_some_and(|d| d.source_size == entry.size && d.source_mtime == mtime);
            if !same {
                tracing::debug!(
                    source_path = entry.source_path,
                    retry_secs = retry.as_secs_f64(),
                    "file younger than settle time; deferred"
                );
                summary.deferred += 1;
                let secs = retry.as_secs_f64();
                summary.deferred_retry_secs = Some(
                    summary
                        .deferred_retry_secs
                        .map_or(secs, |cur: f64| cur.min(secs)),
                );
                continue;
            }
        }
        let reason = match existing {
            None => Some(Reason::New),
            // --force-svg genererar om SVG:erna, vilket kräver att dokumenten konverteras.
            Some(_) if opts.force || opts.force_svg => Some(Reason::Forced),
            Some(d) if d.md != target.md || d.collides_with != target.collides_with => {
                Some(Reason::Moved)
            }
            Some(d) if reconvert.contains(&d.key) => Some(Reason::Reconvert),
            Some(d) if d.status == DocStatus::Failed || d.needs_retry => Some(Reason::Retry),
            Some(d) if now_supported(d, &entry, &services.converters, config) => {
                Some(Reason::NowSupported)
            }
            Some(d)
                if !unstable
                    && !opts.verify_hashes
                    && d.source_size == entry.size
                    && d.source_mtime == mtime =>
            {
                None
            }
            Some(d) => {
                let hash = fsio::sha256_file(&entry.abs_path);
                match hash {
                    Ok(h) if h == d.source_sha256 => {
                        if d.source_mtime != mtime || d.source_size != entry.size {
                            let mut touched = d.clone();
                            touched.source_mtime = mtime.clone();
                            touched.source_size = entry.size;
                            touches.push(touched);
                        }
                        None
                    }
                    Ok(h) => {
                        sha = Some(h);
                        Some(Reason::Changed)
                    }
                    Err(_) => Some(Reason::Changed),
                }
            }
        };
        match reason {
            None => summary.unchanged += 1,
            Some(reason) => works.push(Work {
                old_md: existing.map(|d| d.md.clone()).filter(|m| *m != target.md),
                entry,
                target,
                id,
                sha,
                reason,
            }),
        }
    }

    // Borttagning: undantagna källor alltid, försvunna med --prune (utom under en
    // post som inte kunde läsas, granskningsfix 8).
    let mut removals: Vec<(DocRecord, &'static str)> = Vec::new();
    for doc in index_view.docs() {
        if by_source.contains_key(doc.source_path.as_str()) {
            continue;
        }
        if crawl.filters.is_excluded(&doc.source_path) {
            removals.push((doc.clone(), "excluded"));
        } else if crawl.is_protected(&doc.source_path) {
            tracing::warn!(
                source_path = doc.source_path,
                "source could not be read; output kept"
            );
            summary.vanished_kept += 1;
        } else if opts.prune {
            removals.push((doc.clone(), "pruned"));
        } else {
            summary.vanished_kept += 1;
        }
    }
    let mut stray_md: Vec<String> = rplan
        .stray_md
        .iter()
        .map(|p| rel_slash(p))
        .filter(|md| !planned.protects(&opts.dst, md))
        .filter(|md| {
            let guess = md_to_source_guess(md);
            (opts.prune || crawl.filters.is_excluded(&guess)) && !crawl.is_protected(&guess)
        })
        .collect();

    // Spärr mot massborttagning (WP11): försvunna källor och .md utan post behålls.
    let mut prune = opts.prune;
    if let Some(guard) = opts.delete_guard.filter(|_| opts.prune) {
        let pruned = removals.iter().filter(|(_, why)| *why == "pruned").count();
        let stray_pruned = stray_md
            .iter()
            .filter(|md| !crawl.filters.is_excluded(&md_to_source_guess(md)))
            .count();
        if let Some(reason) = guard.check(
            pruned + stray_pruned,
            index_view.docs().count(),
            crawl.entries.len(),
        ) {
            tracing::error!(
                reason,
                kept = pruned,
                "delete guard: removals of vanished sources skipped, output kept; run `docmirror convert --prune` by hand if this is intended"
            );
            removals.retain(|(_, why)| *why != "pruned");
            stray_md.retain(|md| crawl.filters.is_excluded(&md_to_source_guess(md)));
            summary.vanished_kept += pruned;
            summary.delete_guard = Some(reason);
            prune = false;
        }
    }

    if opts.dry_run {
        for w in &works {
            summary.plan.push(format!(
                "convert {} -> {} ({})",
                w.entry.source_path,
                w.target.md,
                w.reason.as_str()
            ));
        }
        for (d, why) in &removals {
            summary
                .plan
                .push(format!("remove {} ({why}: {})", d.md, d.source_path));
        }
        for md in &stray_md {
            summary.plan.push(format!("remove {md} (no doc record)"));
        }
        summary.converted = works.len();
        summary.removed_docs = removals.len();
        finish(&mut summary, started);
        return Ok(summary);
    }
    let Some(store) = slot.as_mut() else {
        return Err(PipelineError::Layout("index store not open".into()));
    };

    // Kontroll av konverteringstjänsterna innan något skrivs (bara om någon fil ska
    // till en riktig konverterare).
    let needs_converter = works.iter().any(|w| {
        if w.entry.size > config.max_file_size {
            return false;
        }
        let head = read_head(&w.entry.abs_path).unwrap_or_default();
        router::route_for(&w.entry.source_path, &head).route != Route::Unsupported
    });
    if needs_converter {
        let mut checked: Vec<&str> = Vec::new();
        let mut routes = vec![Route::Native];
        if config.vlm.enabled {
            routes.push(Route::Vlm);
        }
        for route in routes {
            let conv = services.converters.get(route);
            if checked.contains(&conv.name()) {
                continue;
            }
            checked.push(conv.name());
            conv.preflight().await.map_err(PipelineError::Unavailable)?;
        }
        services
            .images
            .preflight()
            .await
            .map_err(PipelineError::Unavailable)?;
    }

    // Uppdatera mtime för oförändrade filer (långsam väg).
    if !touches.is_empty() {
        store.apply_batch(touches.into_iter().map(JournalOp::upsert).collect())?;
    }

    // Ta bort utdata för undantagna/försvunna källor (post först, sedan fil).
    let mut freed_assets: BTreeSet<Id> = BTreeSet::new();
    for (doc, why) in &removals {
        store.apply(JournalOp::remove(doc.key))?;
        if !planned.protects(&opts.dst, &doc.md) {
            remove_md(&opts.dst, &doc.md)?;
        }
        if *why == "excluded" {
            freed_assets.extend(doc.assets.iter().copied());
        }
        tracing::info!(
            source_path = doc.source_path,
            md = doc.md,
            reason = why,
            "removed output"
        );
        summary.removed_docs += 1;
    }
    for md in &stray_md {
        remove_md(&opts.dst, md)?;
        tracing::info!(md, "removed .md without doc record");
    }

    // Asset-poster utan fil och utan referenser tas bort direkt.
    for id in &rplan.missing_asset_files {
        if store.index().refcount(id) == 0 && store.index().asset(id).is_some() {
            store.apply(JournalOp::remove(id))?;
        }
    }

    // Konvertering.
    let env = Arc::new(TaskEnv {
        config: config.clone(),
        services: services.clone(),
        assets: RunAssets::new(store.index().clone()),
        dst: opts.dst.clone(),
        force_svg: opts.force_svg,
    });
    let mut queue = works.into_iter();
    let mut running: JoinSet<Result<Output, PipelineError>> = JoinSet::new();
    let mut in_flight: HashMap<tokio::task::Id, Work> = HashMap::new();
    let mut since_checkpoint = 0usize;
    let workers = config.workers.max(1);
    let mut fatal: Option<PipelineError> = None;
    let mut interrupted: Option<String> = None;
    let mut grace: Option<Pin<Box<tokio::time::Sleep>>> = None;
    let mut aborted = 0usize;
    let grace_period = Duration::from_secs(config.shutdown_grace_secs);
    loop {
        // En signal som redan kommit stoppar schemaläggningen direkt.
        if interrupted.is_none()
            && let Poll::Ready(signal) = poll_fn(|cx| Poll::Ready(shutdown.as_mut().poll(cx))).await
        {
            begin_shutdown(&signal, running.len(), grace_period, &mut grace);
            interrupted = Some(signal);
        }
        while fatal.is_none() && interrupted.is_none() && running.len() < workers {
            let Some(work) = queue.next() else { break };
            tracing::debug!(
                source_path = work.entry.source_path,
                reason = work.reason.as_str(),
                "converting"
            );
            let env2 = env.clone();
            let w2 = work.clone();
            let handle = running.spawn(async move {
                let started = Instant::now();
                process(&env2, w2).await.map(|mut out| {
                    out.elapsed_secs = started.elapsed().as_secs_f64();
                    out
                })
            });
            in_flight.insert(handle.id(), work);
        }
        let event = poll_fn(|cx| {
            if interrupted.is_none()
                && let Poll::Ready(signal) = shutdown.as_mut().poll(cx)
            {
                return Poll::Ready(Event::Shutdown(signal));
            }
            if let Some(g) = grace.as_mut()
                && g.as_mut().poll(cx).is_ready()
            {
                return Poll::Ready(Event::GraceOver);
            }
            running
                .poll_join_next_with_id(cx)
                .map(|j| Event::Joined(j.map(Box::new)))
        })
        .await;
        let joined = match event {
            Event::Shutdown(signal) => {
                begin_shutdown(&signal, running.len(), grace_period, &mut grace);
                interrupted = Some(signal);
                continue;
            }
            Event::GraceOver => {
                tracing::warn!(
                    running = running.len(),
                    "shutdown grace period over; aborting running files"
                );
                running.abort_all();
                grace = None;
                continue;
            }
            Event::Joined(None) => break,
            Event::Joined(Some(joined)) => *joined,
        };
        let output = match joined {
            Ok((tid, Ok(out))) => {
                in_flight.remove(&tid);
                out
            }
            Ok((tid, Err(e))) => {
                in_flight.remove(&tid);
                tracing::error!(error = %e, "fatal error; stopping after running tasks");
                fatal.get_or_insert(e);
                continue;
            }
            Err(join_err) if join_err.is_cancelled() => {
                // Avbruten vid nedstängning: inget skrevs, filen tas nästa körning.
                in_flight.remove(&join_err.id());
                aborted += 1;
                continue;
            }
            Err(join_err) => {
                let Some(work) = in_flight.remove(&join_err.id()) else {
                    continue;
                };
                let reason = format!("internt fel vid konvertering: {join_err}");
                failed_output(&env, &work, None, &reason)
            }
        };
        commit(store, output, &planned, &opts.dst, &mut summary)?;
        since_checkpoint += 1;
        if since_checkpoint >= config.checkpoint_interval {
            store.checkpoint(&now())?;
            since_checkpoint = 0;
        }
    }
    if let Some(e) = fatal {
        return Err(e);
    }
    if let Some(signal) = interrupted {
        store.checkpoint(&now())?;
        finish(&mut summary, started);
        tracing::warn!(
            signal,
            not_started = queue.len(),
            aborted,
            converted = summary.converted,
            "convert interrupted; checkpoint written, remaining files are converted next run"
        );
        summary.interrupted = Some(signal);
        return Ok(summary);
    }

    // Assets utan referenser.
    let missing: HashSet<Id> = rplan.missing_asset_files.iter().copied().collect();
    let to_remove: Vec<AssetRecord> = store
        .index()
        .unreferenced_assets()
        .into_iter()
        .filter(|id| prune || freed_assets.contains(id) || missing.contains(id))
        .filter_map(|id| store.index().asset(&id).cloned())
        .collect();
    for asset in to_remove {
        store.apply(JournalOp::remove(asset.key))?;
        let path = opts.dst.join(&asset.path);
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(io_err(path)(e)),
        }
        if let Some(dir) = path.parent() {
            let _ = fs::remove_dir(dir); // bara om tom
        }
        summary.removed_assets += 1;
    }

    store.checkpoint(&now())?;
    finish(&mut summary, started);
    tracing::info!(
        files = summary.files,
        converted = summary.converted,
        unchanged = summary.unchanged,
        by_status = ?summary.by_status,
        skipped_hidden = summary.skipped_hidden,
        skipped_temp = summary.skipped_temp,
        excluded = summary.excluded,
        ignored_dirs = summary.ignored_dirs,
        unreadable = summary.unreadable.len(),
        removed_docs = summary.removed_docs,
        removed_assets = summary.removed_assets,
        pages = summary.pages,
        images = summary.images,
        reused_assets = summary.reused_assets,
        elapsed_secs = summary.elapsed_secs,
        pages_per_sec = summary.pages_per_sec,
        images_per_sec = summary.images_per_sec,
        failed = summary.failed.len(),
        "convert finished"
    );
    Ok(summary)
}

/// Filer vars mtime ligger så här nära (eller efter) crawlningens start räknas som
/// instabila: hashen kontrolleras alltid (granskningsfix 11).
const UNSTABLE_WINDOW: Duration = Duration::from_secs(2);

/// Settle-tid (WP11): hur länge till en fil med ändringstiden `mtime` är minst `min_age`
/// gammal, räknat från `now`; `None` om den redan är det. En mtime i framtiden räknas
/// som ung bara inom `min_age` (längre fram är det klockfel, och filen konverteras som
/// vanligt i stället för att skjutas upp för alltid).
pub fn settle_remaining(mtime: SystemTime, now: SystemTime, min_age: Duration) -> Option<Duration> {
    if min_age.is_zero() {
        return None;
    }
    match now.duration_since(mtime) {
        Ok(age) => min_age.checked_sub(age).filter(|d| !d.is_zero()),
        Err(e) => {
            let ahead = e.duration();
            (ahead < min_age).then(|| ahead + min_age)
        }
    }
}

fn begin_shutdown(
    signal: &str,
    running: usize,
    grace_period: Duration,
    grace: &mut Option<Pin<Box<tokio::time::Sleep>>>,
) {
    tracing::warn!(
        signal,
        running,
        grace_secs = grace_period.as_secs(),
        "shutdown requested; no new files are started"
    );
    *grace = Some(Box::pin(tokio::time::sleep(grace_period)));
}

fn apply_crawl_stats(summary: &mut Summary, s: &CrawlStats) {
    summary.skipped_hidden = s.hidden;
    summary.skipped_temp = s.temp;
    summary.skipped_symlinks = s.symlinks;
    summary.skipped_unreadable = s.unreadable;
    summary.excluded = s.excluded;
    summary.ignored_dirs = s.ignored_dirs;
}

fn finish(summary: &mut Summary, started: Instant) {
    let secs = started.elapsed().as_secs_f64();
    summary.elapsed_secs = secs;
    if secs > 0.0 {
        summary.pages_per_sec = summary.pages as f64 / secs;
        summary.images_per_sec = summary.images as f64 / secs;
    }
}

/// Absolut, kanonisk form av en sökväg som kanske inte finns ännu: närmaste befintliga
/// förfader kanoniseras (symlänkar och `..` löses upp), resten läggs till lexikalt.
fn resolve_path(p: &Path) -> PathBuf {
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|d| d.join(p))
            .unwrap_or_else(|_| p.to_path_buf())
    };
    let mut base = abs.as_path();
    let mut tail: Vec<Component<'_>> = Vec::new();
    loop {
        if let Ok(canon) = fs::canonicalize(base) {
            let mut out = canon;
            for c in tail.iter().rev() {
                match c {
                    Component::ParentDir => {
                        out.pop();
                    }
                    Component::CurDir => {}
                    other => out.push(other.as_os_str()),
                }
            }
            return out;
        }
        match (base.components().next_back(), base.parent()) {
            (Some(last), Some(parent)) => {
                tail.push(last);
                base = parent;
            }
            _ => return abs.clone(),
        }
    }
}

/// Placeringen av `SRC`, `DST` och `state_dir` (granskningsfix 3): jämförs efter
/// [`resolve_path`], så att relativa sökvägar, `..` och symlänkar inte tar sig förbi.
/// `DST` får inte vara `SRC` eller ligga i det, `SRC` inte ligga i `DST`, `state_dir`
/// inte ligga i (eller vara) `SRC` eller `DST`, och `SRC` inte ligga i `state_dir`.
fn check_layout(src: &Path, dst: &Path, state: &Path) -> Result<(), PipelineError> {
    let (s, d, st) = (resolve_path(src), resolve_path(dst), resolve_path(state));
    let fail = |what: String| {
        Err(PipelineError::Layout(format!(
            "{what} (resolved: source {}, target {}, state_dir {})",
            s.display(),
            d.display(),
            st.display()
        )))
    };
    if d == s {
        return fail(format!(
            "target {} is the source tree {}; use a separate directory",
            dst.display(),
            src.display()
        ));
    }
    if d.starts_with(&s) {
        return fail(format!(
            "target {} must not be inside the source tree {}",
            dst.display(),
            src.display()
        ));
    }
    if s.starts_with(&d) {
        return fail(format!(
            "source tree {} must not be inside the target {}",
            src.display(),
            dst.display()
        ));
    }
    if st.starts_with(&s) {
        return fail(format!(
            "state_dir {} must not be inside the source tree {}",
            state.display(),
            src.display()
        ));
    }
    if st.starts_with(&d) {
        return fail(format!(
            "state_dir {} must not be the target or inside it ({})",
            state.display(),
            dst.display()
        ));
    }
    if s.starts_with(&st) {
        return fail(format!(
            "source tree {} must not be inside state_dir {}",
            src.display(),
            state.display()
        ));
    }
    Ok(())
}

fn rel_slash(p: &Path) -> String {
    p.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Trolig källsökväg för en `.md` utan post: `.md` och ett eventuellt kollisionssuffix
/// (`~xxxxxx`) bort. Används bara för att avgöra om den hör till en undantagen sökväg.
fn md_to_source_guess(md: &str) -> String {
    let base = md.strip_suffix(MD_EXTENSION).unwrap_or(md);
    match base.rsplit_once('~') {
        Some((stem, suffix))
            if suffix.len() >= paths::COLLISION_ID_CHARS
                && suffix.bytes().all(|b| crate::index::ALPHABET.contains(&b)) =>
        {
            stem.to_owned()
        }
        _ => base.to_owned(),
    }
}

/// De planerade `.md`-sökvägarna i körningen. Med `case_insensitive_target` kan en
/// gammal `.md` som bara skiljer sig i skiftläge (eller Unicode-form) vara *samma fil*
/// som en planerad på ett skiftlägesokänsligt `DST` (granskningsfix 6); den får då
/// aldrig tas bort.
struct PlannedMd {
    exact: HashSet<String>,
    folded: HashMap<String, String>,
    case_insensitive: bool,
}

impl PlannedMd {
    fn new(mds: impl Iterator<Item = String>, case_insensitive: bool) -> Self {
        let mut exact = HashSet::new();
        let mut folded = HashMap::new();
        for md in mds {
            if case_insensitive {
                folded.insert(paths::fold_key(&md, true), md.clone());
            }
            exact.insert(md);
        }
        Self {
            exact,
            folded,
            case_insensitive,
        }
    }

    /// Sant om `md` inte får tas bort: den är planerad, eller den viks till en planerad
    /// sökväg och är (eller kan vara) samma fil.
    fn protects(&self, dst: &Path, md: &str) -> bool {
        if self.exact.contains(md) {
            return true;
        }
        if !self.case_insensitive {
            return false;
        }
        match self.folded.get(&paths::fold_key(md, true)) {
            Some(planned) => same_file(&dst.join(md), &dst.join(planned)),
            None => false,
        }
    }
}

/// Sant om `a` och `b` är samma fil, eller om det inte går att avgöra (försiktigt: då
/// tas inget bort). Saknas `a` finns inget att ta bort; saknas `b` är de olika filer.
fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let Ok(ma) = fs::symlink_metadata(a) else {
            return true;
        };
        match fs::symlink_metadata(b) {
            Ok(mb) => ma.dev() == mb.dev() && ma.ino() == mb.ino(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            Err(_) => true,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (a, b);
        true
    }
}

/// Tar bort en `.md` och därefter tomma föräldrakataloger upp till (men inte) `DST`.
fn remove_md(dst: &Path, md: &str) -> Result<(), PipelineError> {
    if !paths::is_safe_relative(md) || md.starts_with(&format!("{ASSETS_DIR}/")) {
        return Ok(());
    }
    let path = dst.join(md);
    match fs::remove_file(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(io_err(path)(e)),
    }
    let mut dir = path.parent();
    while let Some(d) = dir {
        if d == dst || !d.starts_with(dst) || fs::remove_dir(d).is_err() {
            break;
        }
        dir = d.parent();
    }
    Ok(())
}

/// Journalför ett färdigt dokument: först dess assets, sedan skrivs `.md` (atomiskt),
/// sist `doc`-posten; därefter städas en flyttad `.md`. Kan posten inte sparas eller
/// `.md` inte skrivas blir det ett fel för just den filen (granskningsfix 1, 2): den
/// listas som misslyckad och försöks igen nästa körning. Bara fel i journalen eller
/// indexfilen avbryter körningen.
fn commit(
    store: &mut IndexStore,
    out: Output,
    planned: &PlannedMd,
    dst: &Path,
    summary: &mut Summary,
) -> Result<(), PipelineError> {
    let Output {
        mut record,
        content,
        assets,
        old_md,
        pages,
        images_stored,
        images_reused,
        images_skipped,
        images_failed,
        images_vector_failed,
        elapsed_secs,
    } = out;
    if let Err(e) = store.index().check_doc(&record) {
        let reason = format!("posten för {} kan inte sparas: {e}", record.md);
        return file_failed(store, summary, &record, reason);
    }
    // Assets före den .md som länkar till dem.
    if !assets.is_empty() {
        match store.apply_batch(assets.into_iter().map(JournalOp::upsert).collect()) {
            Ok(()) => {}
            Err(e) if e.is_fatal() => return Err(e.into()),
            Err(e) => {
                let reason = format!("bildernas poster kan inte sparas: {e}");
                return file_failed(store, summary, &record, reason);
            }
        }
    }
    match writer::write(dst, &record.md, &content) {
        Ok(sha) => record.md_sha256 = sha,
        Err(e) => {
            let reason = format!("{} kunde inte skrivas: {e}", record.md);
            return file_failed(store, summary, &record, reason);
        }
    }

    let mut ops = Vec::new();
    // En annan post som äger målsökvägen (försvunnen källa eller ändrad kollision)
    // tas bort; dess .md har just skrivits över.
    if let Some(owner) = store.index().doc_by_md(&record.md)
        && owner.key != record.key
    {
        ops.push(JournalOp::remove(owner.key));
    }
    let status = record.status;
    let reason = record.status_reason.clone();
    let result = DocResult {
        source_path: record.source_path.clone(),
        filetype: record.filetype.clone(),
        route: record.route.map(|r| {
            match r {
                crate::index::Route::Native => "native",
                crate::index::Route::Vlm => "vlm",
            }
            .to_owned()
        }),
        status: record.status,
        pages,
        images: images_stored + images_reused,
        elapsed_secs,
    };
    ops.push(JournalOp::upsert(record.clone()));
    match store.apply_batch(ops) {
        Ok(()) => {}
        Err(e) if e.is_fatal() => return Err(e.into()),
        Err(e) => {
            if store.index().doc_by_md(&record.md).is_none()
                && let Err(re) = remove_md(dst, &record.md)
            {
                tracing::warn!(md = record.md, error = %re, "cannot remove .md without record");
            }
            let why = format!("posten för {} kan inte sparas: {e}", record.md);
            return file_failed(store, summary, &record, why);
        }
    }
    summary.documents.push(result);

    if let Some(old) = old_md
        && !planned.protects(dst, &old)
        && store.index().doc_by_md(&old).is_none()
        && let Err(e) = remove_md(dst, &old)
    {
        // Ingen post pekar på den längre; den tas som `.md` utan post med --prune.
        tracing::warn!(md = old, error = %e, "cannot remove previous .md");
    }

    summary.converted += 1;
    *summary
        .by_status
        .entry(status_key(status).to_owned())
        .or_insert(0) += 1;
    summary.pages += pages;
    summary.images += images_stored + images_reused;
    summary.reused_assets += images_reused;
    summary.new_assets += images_stored;
    summary.images_skipped += images_skipped;
    summary.images_failed += images_failed;
    summary.images_vector_failed += images_vector_failed;
    if status == DocStatus::Failed {
        summary.failed.push(FailedFile {
            source_path: record.source_path,
            reason: reason.unwrap_or_default(),
        });
    }
    Ok(())
}

fn status_key(status: DocStatus) -> &'static str {
    match status {
        DocStatus::Ok => "ok",
        DocStatus::Partial => "partial",
        DocStatus::Unsupported => "unsupported",
        DocStatus::Failed => "failed",
    }
}

/// En fil vars utdata inte kunde sparas: loggas, räknas som `failed` och listas. En
/// befintlig post för källan markeras med `needs_retry`, så att filen konverteras igen
/// nästa körning även om källan är oförändrad.
fn file_failed(
    store: &mut IndexStore,
    summary: &mut Summary,
    record: &DocRecord,
    reason: String,
) -> Result<(), PipelineError> {
    tracing::error!(
        source_path = record.source_path,
        md = record.md,
        reason,
        "cannot write output for file; it is retried next run"
    );
    if let Some(old) = store.index().doc_by_source(&record.source_path)
        && !old.needs_retry
    {
        let mut old = old.clone();
        old.needs_retry = true;
        match store.apply(JournalOp::upsert(old)) {
            Ok(()) => {}
            Err(e) if e.is_fatal() => return Err(e.into()),
            Err(e) => tracing::warn!(error = %e, "cannot mark record for retry"),
        }
    }
    summary.converted += 1;
    *summary
        .by_status
        .entry(status_key(DocStatus::Failed).to_owned())
        .or_insert(0) += 1;
    summary.failed.push(FailedFile {
        source_path: record.source_path.clone(),
        reason,
    });
    Ok(())
}

/// Läser de första byten (för routning).
fn read_head(path: &Path) -> io::Result<Vec<u8>> {
    let mut f = fs::File::open(path)?;
    let mut buf = vec![0u8; 512];
    let mut n = 0;
    while n < buf.len() {
        let r = f.read(&mut buf[n..])?;
        if r == 0 {
            break;
        }
        n += r;
    }
    buf.truncate(n);
    Ok(buf)
}

/// Orsaken för en fil som är större än `max_file_size` (granskningsfix 14).
pub const TOO_LARGE_REASON: &str = "filen är större än max_file_size";

/// Konverterar en fil och renderar dess `.md` (som skrivs av [`commit`]).
async fn process(env: &TaskEnv, work: Work) -> Result<Output, PipelineError> {
    let path = work.entry.abs_path.clone();
    let sha = match work.sha.clone() {
        Some(s) => s,
        None => {
            let p = path.clone();
            match tokio::task::spawn_blocking(move || fsio::sha256_file(&p)).await {
                Ok(Ok(s)) => s,
                Ok(Err(e)) => {
                    let reason = format!("källfilen kunde inte läsas: {e}");
                    return Ok(failed_output(env, &work, None, &reason));
                }
                Err(e) => {
                    let reason = format!("internt fel vid hashning: {e}");
                    return Ok(failed_output(env, &work, None, &reason));
                }
            }
        }
    };
    // För stora filer konverteras inte.
    if work.entry.size > env.config.max_file_size {
        let filetype = router::route_for(&work.entry.source_path, b"").filetype;
        tracing::warn!(
            source_path = work.entry.source_path,
            size = work.entry.size,
            max_file_size = env.config.max_file_size,
            "file is larger than max_file_size; not converted"
        );
        let doc = ConvertedDocument::unsupported(&filetype, TOO_LARGE_REASON);
        return Ok(write_doc(env, &work, &sha, doc, &[], Vec::new(), false));
    }
    let head = match read_head(&path) {
        Ok(h) => h,
        Err(e) => {
            let reason = format!("källfilen kunde inte läsas: {e}");
            return Ok(failed_output(env, &work, Some(&sha), &reason));
        }
    };
    let decision = router::route_for(&work.entry.source_path, &head);
    let file = SourceFile {
        abs_path: path,
        source_path: work.entry.source_path.clone(),
        filetype: decision.filetype.clone(),
        size: work.entry.size,
        mtime: work.entry.mtime,
    };
    let converters = &env.services.converters;
    let opts = ConvertOptions::from_config(&env.config, decision.route);
    let mut doc = match converters.get(decision.route).convert(&file, &opts).await {
        Ok(d) => d,
        Err(e) => ConvertedDocument::failed(&decision.filetype, decision.route, e.to_string()),
    };
    if decision.route == Route::Unsupported
        && let Some(reason) = &decision.reason
        && doc.status_reason.is_none()
    {
        doc.status_reason = Some(reason.clone());
    }

    // Omroutning: skannad PDF → VLM (om påslagen).
    let mut needs_retry = false;
    let policy = RoutePolicy {
        vlm_enabled: env.config.vlm.enabled,
        min_chars_per_page: env.config.vlm.min_chars_per_page,
    };
    if let Some(new_route) = router::refine_route(&doc, &policy) {
        let vlm_opts = ConvertOptions {
            page_count_hint: doc.counts.pages,
            ..ConvertOptions::from_config(&env.config, new_route)
        };
        match converters.get(new_route).convert(&file, &vlm_opts).await {
            // Bara ok/partial ersätter native-resultatet. docling-rs svarar 422 (blir
            // `unsupported`) när alla VLM-sidor misslyckas, t.ex. fel modell i vLLM.
            Ok(d) if matches!(d.status, DocStatus::Ok | DocStatus::Partial) => doc = d,
            Ok(d) => {
                let why = d.status_reason.unwrap_or_default();
                tracing::warn!(
                    source_path = file.source_path,
                    reason = why,
                    "VLM route failed; keeping native result"
                );
                doc.status = DocStatus::Partial;
                doc.status_reason = Some(format!("VLM-vägen misslyckades: {why}"));
            }
            Err(e) => {
                // Tjänsten nåddes inte: försök igen nästa körning (granskningsfix 5).
                let transport = matches!(e, ConvertError::Unavailable(_));
                tracing::warn!(source_path = file.source_path, error = %e, retry = transport, "VLM route failed; keeping native result");
                doc.status = DocStatus::Partial;
                doc.status_reason = Some(if transport {
                    format!("VLM-vägen misslyckades (försöks igen nästa körning): {e}")
                } else {
                    format!("VLM-vägen misslyckades: {e}")
                });
                needs_retry |= transport;
            }
        }
    }
    if doc.filetype.is_empty() {
        doc.filetype = decision.filetype.clone();
    }

    // Bildflödet.
    let mut rendered = Vec::new();
    let mut assets = Vec::new();
    let (mut stored, mut reused, mut skipped, mut failed, mut vector_failed) = (0, 0, 0, 0, 0);
    let mut images_retry = false;
    for img in doc.images() {
        let ctx = ImageContext {
            dst: &env.dst,
            source_path: &file.source_path,
            min_side_px: env.config.images.min_side_px,
            no_svg: !env.config.svg.enabled,
            force_svg: env.force_svg,
            classification: img.classification.as_ref(),
            assets: &env.assets,
        };
        let ProcessedImage {
            asset,
            link_target_path,
            status,
            vector_failed: vf,
            needs_retry: retry,
        } = env.services.images.process(&img.data, &ctx).await?;
        images_retry |= retry;
        if let Some(reason) = vf {
            tracing::warn!(
                source_path = file.source_path,
                reason,
                "image stored as raster after failed vectorization"
            );
            vector_failed += 1;
        }
        match (status, asset, link_target_path) {
            (ImageStatus::Stored { reused: r }, Some(asset), Some(target)) => {
                if r {
                    reused += 1;
                } else {
                    stored += 1;
                }
                rendered.push(RenderedImage::Linked {
                    id: asset.key,
                    target,
                });
                assets.push(asset);
            }
            (ImageStatus::Skipped { reason }, _, _) => {
                tracing::info!(source_path = file.source_path, reason, "image skipped");
                skipped += 1;
                rendered.push(RenderedImage::Skipped(reason));
            }
            (ImageStatus::Failed { reason }, _, _) => {
                tracing::warn!(source_path = file.source_path, reason, "image failed");
                failed += 1;
                rendered.push(RenderedImage::Failed(reason));
            }
            (ImageStatus::Stored { .. }, _, _) => {
                failed += 1;
                rendered.push(RenderedImage::Failed(
                    "bildflödet gav ingen asset".to_owned(),
                ));
            }
        }
    }
    if failed > 0 && doc.status == DocStatus::Ok {
        doc.status = DocStatus::Partial;
        doc.status_reason = Some(format!("{failed} bild(er) kunde inte lagras"));
    }
    if vector_failed > 0 && doc.status == DocStatus::Ok {
        doc.status = DocStatus::Partial;
        let retry_note = if images_retry {
            " (försöks igen nästa körning)"
        } else {
            ""
        };
        doc.status_reason = Some(format!(
            "{vector_failed} bild(er) kunde inte vektoriseras; originalrastret används{retry_note}"
        ));
    }
    needs_retry |= images_retry;

    let out = write_doc(env, &work, &sha, doc, &rendered, assets, needs_retry);
    Ok(Output {
        images_stored: stored,
        images_reused: reused,
        images_skipped: skipped,
        images_failed: failed,
        images_vector_failed: vector_failed,
        ..out
    })
}

/// Ett `failed`-dokument utan innehåll (källan oläslig, intern panik).
fn failed_output(env: &TaskEnv, work: &Work, sha: Option<&str>, reason: &str) -> Output {
    tracing::error!(
        source_path = work.entry.source_path,
        reason,
        "conversion failed"
    );
    let filetype = router::route_for(&work.entry.source_path, b"").filetype;
    let doc = ConvertedDocument::failed(&filetype, Route::Native, reason);
    write_doc(env, work, sha.unwrap_or(""), doc, &[], Vec::new(), false)
}

/// Renderar `.md` och bygger `doc`-posten (utan `md_sha256`, som sätts när filen har
/// skrivits).
fn write_doc(
    env: &TaskEnv,
    work: &Work,
    sha: &str,
    mut doc: ConvertedDocument,
    rendered: &[RenderedImage],
    assets: Vec<AssetRecord>,
    needs_retry: bool,
) -> Output {
    doc.versions
        .insert("docmirror".to_owned(), env!("CARGO_PKG_VERSION").to_owned());
    let source_path = &work.entry.source_path;
    let source_url = match paths::source_url(env.config.source_url_base.as_deref(), source_path) {
        Ok(u) => u,
        Err(e) => {
            tracing::warn!(source_path, error = %e, "cannot build source_url");
            None
        }
    };
    let converted_at = now();
    let mtime = format_mtime(work.entry.mtime);
    let meta = DocMeta {
        id: &work.id,
        source_path,
        source_url: source_url.as_deref(),
        md_path: &work.target.md,
        source_size: work.entry.size,
        source_mtime: &mtime,
        source_sha256: sha,
        converted_at: &converted_at,
        collides_with: work.target.collides_with.as_deref(),
    };
    let content = writer::render(&doc, &meta, rendered, &env.config.normalize);
    if doc.status == DocStatus::Failed {
        tracing::warn!(
            source_path,
            reason = doc.status_reason.as_deref().unwrap_or(""),
            "file failed"
        );
    } else {
        tracing::info!(source_path, md = work.target.md, route = doc.route.as_str(), status = ?doc.status, reason = work.reason.as_str(), needs_retry, "file converted");
    }
    let record = DocRecord {
        key: work.id,
        source_path: source_path.clone(),
        source_url,
        md: work.target.md.clone(),
        md_sha256: String::new(),
        collides_with: work.target.collides_with.clone(),
        source_size: work.entry.size,
        source_mtime: mtime,
        source_sha256: sha.to_owned(),
        filetype: doc.filetype.clone(),
        route: doc.route.to_index(),
        backend: Some(doc.backend.clone()).filter(|b| !b.is_empty()),
        status: doc.status,
        status_reason: doc.status_reason.clone(),
        pages: doc.counts.pages,
        slides: doc.counts.slides,
        sheets: doc.counts.sheets,
        assets: writer::asset_ids(rendered),
        converted_at,
        versions: doc.versions.clone(),
        needs_retry,
    };
    Output {
        record,
        content,
        assets,
        old_md: work.old_md.clone(),
        pages: u64::from(doc.counts.pages.unwrap_or(0)) + u64::from(doc.counts.slides.unwrap_or(0)),
        images_stored: 0,
        images_reused: 0,
        images_skipped: 0,
        images_failed: 0,
        images_vector_failed: 0,
        elapsed_secs: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout_err(src: &Path, dst: &Path, state: &Path) -> Option<String> {
        check_layout(src, dst, state).err().map(|e| e.to_string())
    }

    /// Granskningsfix 3: placeringen jämförs efter kanonisering, så att relativa
    /// sökvägar och `..` inte tar sig förbi kontrollen.
    #[test]
    fn review_03_layout_is_checked_on_resolved_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let src = root.join("src");
        fs::create_dir_all(src.join("sub")).unwrap();
        let dst = root.join("dst");
        let state = root.join("state");
        assert_eq!(layout_err(&src, &dst, &state), None);

        // DST == SRC (med `.` och avslutande `..`), DST i SRC via `..`, SRC i DST.
        let err = layout_err(&src, &src.join("sub/.."), &state).unwrap();
        assert!(err.contains("is the source tree"), "{err}");
        let err = layout_err(&src, &src.join("sub/../ut"), &state).unwrap();
        assert!(err.contains("must not be inside the source tree"), "{err}");
        let err = layout_err(&src, &root, &root.join("x/../state2")).unwrap();
        assert!(err.contains("must not be inside the target"), "{err}");
        // state_dir i SRC, i DST eller lika med DST; SRC i state_dir.
        let err = layout_err(&src, &dst, &src.join("sub/../state")).unwrap();
        assert!(
            err.contains("state_dir") && err.contains("source tree"),
            "{err}"
        );
        let err = layout_err(&src, &dst, &dst.join("state")).unwrap();
        assert!(err.contains("state_dir") && err.contains("target"), "{err}");
        let err = layout_err(&src, &dst, &dst).unwrap();
        assert!(err.contains("state_dir"), "{err}");
        let err = layout_err(&src.join("sub"), &dst, &src).unwrap();
        assert!(err.contains("inside state_dir"), "{err}");

        // Relativ sökväg (från arbetskatalogen) till en katalog i SRC.
        let cwd = std::env::current_dir().unwrap();
        let mut rel = PathBuf::new();
        for _ in 0..cwd.components().count().saturating_sub(1) {
            rel.push("..");
        }
        rel.push(src.strip_prefix("/").unwrap_or(&src));
        rel.push("ut");
        assert!(rel.is_relative());
        let err = layout_err(&src, &rel, &state).unwrap();
        assert!(err.contains("must not be inside the source tree"), "{err}");
    }

    /// Granskningsfix 3: en symlänk till SRC som DST (eller state_dir) upptäcks.
    #[cfg(unix)]
    #[test]
    fn review_03_symlinked_target_inside_source_is_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let src = root.join("src");
        fs::create_dir_all(&src).unwrap();
        std::os::unix::fs::symlink(&src, root.join("länk")).unwrap();
        let err = layout_err(&src, &root.join("länk/ut"), &root.join("state")).unwrap();
        assert!(err.contains("must not be inside the source tree"), "{err}");
        let err = layout_err(&src, &root.join("länk"), &root.join("state")).unwrap();
        assert!(err.contains("is the source tree"), "{err}");
        let err = layout_err(&src, &root.join("dst"), &root.join("länk/state")).unwrap();
        assert!(err.contains("state_dir"), "{err}");
    }

    /// Granskningsfix 6: en `.md` som bara skiljer sig i skiftläge från en planerad tas
    /// inte bort om den är samma fil (skiftlägesokänsligt `DST`), men väl om den är en
    /// annan fil eller om jämförelsen är skiftlägeskänslig.
    #[cfg(unix)]
    #[test]
    fn review_06_case_variant_of_planned_md_is_not_removed_if_same_file() {
        let tmp = tempfile::tempdir().unwrap();
        let dst = tmp.path();
        fs::write(dst.join("rapport.pdf.md"), "x").unwrap();
        // Hårdlänk = samma fil under två namn, som på ett skiftlägesokänsligt system.
        fs::hard_link(dst.join("rapport.pdf.md"), dst.join("Rapport.pdf.md")).unwrap();
        fs::write(dst.join("ANNAN.pdf.md"), "y").unwrap();
        fs::write(dst.join("annan.pdf.md"), "z").unwrap();

        let planned = PlannedMd::new(
            ["rapport.pdf.md".to_owned(), "annan.pdf.md".to_owned()].into_iter(),
            true,
        );
        assert!(planned.protects(dst, "rapport.pdf.md"));
        assert!(planned.protects(dst, "Rapport.pdf.md"));
        assert!(!planned.protects(dst, "ANNAN.pdf.md"));
        assert!(!planned.protects(dst, "okänd.md"));
        // Planerad men inte skriven än: den gamla är en annan fil.
        let fresh = PlannedMd::new(["ny.pdf.md".to_owned()].into_iter(), true);
        fs::write(dst.join("NY.pdf.md"), "old").unwrap();
        assert!(!fresh.protects(dst, "NY.pdf.md"));

        let strict = PlannedMd::new(["rapport.pdf.md".to_owned()].into_iter(), false);
        assert!(!strict.protects(dst, "Rapport.pdf.md"));
    }

    /// Granskningsfix 9: slutkod 130 när körningen avbröts av en signal.
    #[test]
    fn review_09_exit_code_130_when_interrupted() {
        let mut s = Summary::default();
        assert_eq!(s.exit_code(), 0);
        s.failed.push(FailedFile {
            source_path: "a".into(),
            reason: "b".into(),
        });
        assert_eq!(s.exit_code(), 2);
        s.interrupted = Some("SIGTERM".into());
        assert_eq!(s.exit_code(), 130);
        assert!(s.to_human().contains("interrupted by SIGTERM"));
    }

    /// WP11: settle-tiden. Unga filer väntar resten av tiden, gamla väntar inte, en
    /// mtime strax i framtiden väntar, långt i framtiden (klockfel) väntar inte.
    #[test]
    fn wp11_settle_remaining() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let ten = Duration::from_secs(10);
        assert_eq!(
            settle_remaining(now - Duration::from_secs(3), now, ten),
            Some(Duration::from_secs(7))
        );
        assert_eq!(settle_remaining(now - ten, now, ten), None);
        assert_eq!(
            settle_remaining(now - Duration::from_secs(60), now, ten),
            None
        );
        assert_eq!(settle_remaining(now, now, ten), Some(ten));
        assert_eq!(
            settle_remaining(now + Duration::from_secs(2), now, ten),
            Some(Duration::from_secs(12))
        );
        assert_eq!(
            settle_remaining(now + Duration::from_secs(3600), now, ten),
            None
        );
        assert_eq!(settle_remaining(now, now, Duration::ZERO), None);
    }

    /// WP11: spärren mot massborttagning.
    #[test]
    fn wp11_delete_guard() {
        let g = DeleteGuard {
            max_ratio: 0.2,
            floor: 10,
        };
        assert_eq!(g.check(0, 1000, 0), None, "nothing to remove");
        assert!(g.check(1, 3, 0).unwrap().contains("empty"), "empty source");
        assert_eq!(g.check(3, 4, 1), None, "within floor");
        assert_eq!(g.check(200, 1000, 800), None, "exactly the ratio");
        assert!(g.check(201, 1000, 799).unwrap().contains("201 of 1000"));
        assert_eq!(g.check(11, 100, 89), None, "11 <= 20 % of 100");
        assert!(g.check(25, 100, 75).is_some());
        let strict = DeleteGuard {
            max_ratio: 0.0,
            floor: 0,
        };
        assert!(strict.check(1, 100, 99).is_some());
    }
}
