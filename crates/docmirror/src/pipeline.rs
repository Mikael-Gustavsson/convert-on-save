//! `docmirror convert SRC DST`: hela körningen (FR-02, FR-15–17, FR-20).
//!
//! Ordning:
//!
//! 1. `SRC` tolkas (sökväg eller `file://`), reserverade namn i `SRC`-roten kontrolleras
//!    (FR-18) innan något skrivs. `DST` får inte ligga i `SRC` och `state_dir` inte i `DST`.
//! 2. Indexet öppnas (`_index.jsonl` + journalen i `state_dir`), avstämningen planeras och
//!    utförs (temporärfiler och föräldralösa assets bort).
//! 3. Crawl och målsökvägar med kollisionshantering (`paths::plan_targets`).
//! 4. Beslut per fil: oförändrad om `doc`-posten har samma storlek och mtime (snabb väg)
//!    eller samma SHA-256 (långsam väg; då uppdateras bara postens mtime), annars
//!    konvertering. `--force`, ändrad/saknad `.md`, ändrad målsökväg och tidigare
//!    `failed` ger alltid konvertering.
//! 5. Utdata för undantagna källor (`exclude`, `.docmirror-ignore`) tas alltid bort;
//!    för försvunna källor bara med `--prune`.
//! 6. Konvertering med `--workers` samtidiga uppgifter (tokio): routning, konverterare,
//!    omroutning (skannat → VLM), bildflöde, rendering och atomisk skrivning av `.md`.
//!    Varje färdigt dokument journalförs som en batch (assets + doc). Kontrollpunkt var
//!    `checkpoint_interval`:e fil och vid slutet.
//! 7. Assets utan referenser tas bort med `--prune`, och alltid om de bara användes av
//!    undantagna dokument eller om filen saknas.
//!
//! Ett fel i en fil ger status `failed` (med orsak i frontmatter och en förklarande rad
//! i `.md`) och körningen fortsätter. Fel som gör `DST`, indexet eller journalen
//! oanvändbara avbryter körningen ([`PipelineError`]).
//!
//! Med `--dry-run` läses `SRC`, `DST` och journalen, men inget skrivs; planen returneras
//! i [`Summary::plan`].

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

use serde::Serialize;
use thiserror::Error;
use tokio::task::JoinSet;

use crate::config::Config;
use crate::converters::{ConvertOptions, ConverterRegistry, SourceFile};
use crate::crawler::{self, CrawlEntry, CrawlError, CrawlStats};
use crate::fsio;
use crate::images::{
    AssetLookup, ImageContext, ImageError, ImageProcessor, ImageStatus, ProcessedImage,
};
use crate::index::{
    AssetMode, AssetRecord, DocRecord, DocStatus, Id, Index, IndexError, IndexStore, Journal,
    JournalOp, format_timestamp, reconcile,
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

/// Flaggor för en körning.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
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
    /// Processens slutkod: 0 utan fel, 2 om någon fil misslyckades.
    pub fn exit_code(&self) -> u8 {
        if self.failed.is_empty() { 0 } else { 2 }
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
fn now_supported(doc: &DocRecord, entry: &CrawlEntry, converters: &ConverterRegistry) -> bool {
    if doc.status != DocStatus::Unsupported || doc.backend.is_some() {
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
    record: DocRecord,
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

/// Kör `convert`.
pub async fn run(
    opts: &RunOptions,
    config: &Config,
    services: &Services,
) -> Result<Summary, PipelineError> {
    let started = Instant::now();
    let src = paths::parse_source_root(&opts.src)?;
    if !src.is_dir() {
        return Err(PipelineError::SourceNotDir(src));
    }
    paths::check_reserved_in_src(&src, config.case_insensitive_target)?;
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
    let (mut store, index_view, rplan) = if opts.dry_run {
        let mut index = Index::load(&opts.dst)?;
        let journal = Journal::file_path(&config.state_dir);
        if journal.is_file() {
            for op in Journal::read(&journal)?.ops {
                index.apply_replay(&op)?;
            }
        }
        let rplan = reconcile::plan(&opts.dst, &index)?;
        (None, index, rplan)
    } else {
        fs::create_dir_all(&opts.dst).map_err(io_err(&opts.dst))?;
        let logs = config.state_dir.join("logs");
        fs::create_dir_all(&logs).map_err(io_err(&logs))?;
        let stamp: String = now().chars().filter(|c| *c != '-' && *c != ':').collect();
        let log_path = logs.join(format!("run-{stamp}.jsonl"));
        let guard = crate::logging::start_run_log(&log_path).map_err(io_err(&log_path))?;
        summary.log_file = Some(log_path);
        _log_guard = Some(guard);
        tracing::info!(src = %src.display(), dst = %opts.dst.display(), force = opts.force, prune = opts.prune, "convert started");

        let (store, report) = IndexStore::open(&opts.dst, &config.state_dir)?;
        if report.replayed > 0 || report.torn_tail {
            tracing::warn!(
                replayed = report.replayed,
                torn_tail = report.torn_tail,
                "journal replayed (previous run was interrupted)"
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
        let view = store.index().clone();
        (Some(store), view, rplan)
    };

    // Crawl och målsökvägar.
    let crawl = crawler::crawl(&src, config)?;
    apply_crawl_stats(&mut summary, &crawl.stats);
    summary.files = crawl.entries.len();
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
    let planned_md: HashSet<String> = targets.iter().map(|t| t.md.clone()).collect();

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
        let mtime = format_timestamp(entry.mtime);
        let mut sha = None;
        let reason = match existing {
            None => Some(Reason::New),
            // --force-svg genererar om SVG:erna, vilket kräver att dokumenten konverteras.
            Some(_) if opts.force || opts.force_svg => Some(Reason::Forced),
            Some(d) if d.md != target.md || d.collides_with != target.collides_with => {
                Some(Reason::Moved)
            }
            Some(d) if reconvert.contains(&d.key) => Some(Reason::Reconvert),
            Some(d) if d.status == DocStatus::Failed => Some(Reason::Retry),
            Some(d) if now_supported(d, &entry, &services.converters) => Some(Reason::NowSupported),
            Some(d) if d.source_size == entry.size && d.source_mtime == mtime => None,
            Some(d) => {
                let hash = fsio::sha256_file(&entry.abs_path);
                match hash {
                    Ok(h) if h == d.source_sha256 => {
                        let mut touched = d.clone();
                        touched.source_mtime = mtime.clone();
                        touched.source_size = entry.size;
                        touches.push(touched);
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

    // Borttagning: undantagna källor alltid, försvunna med --prune.
    let mut removals: Vec<(DocRecord, &'static str)> = Vec::new();
    for doc in index_view.docs() {
        if by_source.contains_key(doc.source_path.as_str()) {
            continue;
        }
        if crawl.filters.is_excluded(&doc.source_path) {
            removals.push((doc.clone(), "excluded"));
        } else if opts.prune {
            removals.push((doc.clone(), "pruned"));
        } else {
            summary.vanished_kept += 1;
        }
    }
    let stray_md: Vec<String> = rplan
        .stray_md
        .iter()
        .map(|p| rel_slash(p))
        .filter(|md| !planned_md.contains(md))
        .filter(|md| opts.prune || crawl.filters.is_excluded(&md_to_source_guess(md)))
        .collect();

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
    let Some(store) = store.as_mut() else {
        return Err(PipelineError::Layout("index store not open".into()));
    };

    // Kontroll av konverteringstjänsterna innan något skrivs (bara om någon fil ska
    // till en riktig konverterare).
    let needs_converter = works.iter().any(|w| {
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
        remove_md(&opts.dst, &doc.md)?;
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
    loop {
        while fatal.is_none() && running.len() < workers {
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
        let Some(joined) = running.join_next_with_id().await else {
            break;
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
            Err(join_err) => {
                let Some(work) = in_flight.remove(&join_err.id()) else {
                    continue;
                };
                let reason = format!("internt fel vid konvertering: {join_err}");
                match failed_output(&env, &work, None, &reason) {
                    Ok(out) => out,
                    Err(e) => {
                        fatal.get_or_insert(e);
                        continue;
                    }
                }
            }
        };
        commit(store, output, &planned_md, &opts.dst, &mut summary)?;
        since_checkpoint += 1;
        if since_checkpoint >= config.checkpoint_interval {
            store.checkpoint(&now())?;
            since_checkpoint = 0;
        }
    }
    if let Some(e) = fatal {
        store.checkpoint(&now())?;
        return Err(e);
    }

    // Assets utan referenser.
    let missing: HashSet<Id> = rplan.missing_asset_files.iter().copied().collect();
    let to_remove: Vec<AssetRecord> = store
        .index()
        .unreferenced_assets()
        .into_iter()
        .filter(|id| opts.prune || freed_assets.contains(id) || missing.contains(id))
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

/// `DST` får inte ligga i `SRC`; `state_dir` får inte ligga i `DST`.
fn check_layout(src: &Path, dst: &Path, state: &Path) -> Result<(), PipelineError> {
    let canon = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let (src_c, dst_c, state_c) = (canon(src), canon(dst), canon(state));
    if dst_c.starts_with(&src_c) {
        return Err(PipelineError::Layout(format!(
            "target {} must not be inside the source tree {}",
            dst.display(),
            src.display()
        )));
    }
    if state_c.starts_with(&dst_c) {
        return Err(PipelineError::Layout(format!(
            "state_dir {} must not be inside the target {}",
            state.display(),
            dst.display()
        )));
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

/// Journalför ett färdigt dokument och städar en flyttad `.md`.
fn commit(
    store: &mut IndexStore,
    out: Output,
    planned_md: &HashSet<String>,
    dst: &Path,
    summary: &mut Summary,
) -> Result<(), PipelineError> {
    let rec = out.record;
    let mut ops: Vec<JournalOp> = out.assets.into_iter().map(JournalOp::upsert).collect();
    // En annan post som äger målsökvägen (försvunnen källa eller ändrad kollision)
    // tas bort; dess .md har just skrivits över.
    if let Some(owner) = store.index().doc_by_md(&rec.md)
        && owner.key != rec.key
    {
        ops.push(JournalOp::remove(owner.key));
    }
    let status = rec.status;
    let source_path = rec.source_path.clone();
    let reason = rec.status_reason.clone();
    summary.documents.push(DocResult {
        source_path: rec.source_path.clone(),
        filetype: rec.filetype.clone(),
        route: rec.route.map(|r| {
            match r {
                crate::index::Route::Native => "native",
                crate::index::Route::Vlm => "vlm",
            }
            .to_owned()
        }),
        status: rec.status,
        pages: out.pages,
        images: out.images_stored + out.images_reused,
        elapsed_secs: out.elapsed_secs,
    });
    ops.push(JournalOp::upsert(rec));
    store.apply_batch(ops)?;

    if let Some(old) = out.old_md
        && !planned_md.contains(&old)
        && store.index().doc_by_md(&old).is_none()
    {
        remove_md(dst, &old)?;
    }

    summary.converted += 1;
    let key = match status {
        DocStatus::Ok => "ok",
        DocStatus::Partial => "partial",
        DocStatus::Unsupported => "unsupported",
        DocStatus::Failed => "failed",
    };
    *summary.by_status.entry(key.to_owned()).or_insert(0) += 1;
    summary.pages += out.pages;
    summary.images += out.images_stored + out.images_reused;
    summary.reused_assets += out.images_reused;
    summary.new_assets += out.images_stored;
    summary.images_skipped += out.images_skipped;
    summary.images_failed += out.images_failed;
    summary.images_vector_failed += out.images_vector_failed;
    if status == DocStatus::Failed {
        summary.failed.push(FailedFile {
            source_path,
            reason: reason.unwrap_or_default(),
        });
    }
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

/// Konverterar en fil och skriver dess `.md`.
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
                    return failed_output(env, &work, None, &reason);
                }
                Err(e) => {
                    let reason = format!("internt fel vid hashning: {e}");
                    return failed_output(env, &work, None, &reason);
                }
            }
        }
    };
    let head = match read_head(&path) {
        Ok(h) => h,
        Err(e) => {
            let reason = format!("källfilen kunde inte läsas: {e}");
            return failed_output(env, &work, Some(&sha), &reason);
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
    let policy = RoutePolicy {
        vlm_enabled: env.config.vlm.enabled,
        min_chars_per_page: env.config.vlm.min_chars_per_page,
    };
    if let Some(new_route) = router::refine_route(&doc, &policy) {
        let vlm_opts = ConvertOptions::from_config(&env.config, new_route);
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
                tracing::warn!(source_path = file.source_path, error = %e, "VLM route failed; keeping native result");
                doc.status = DocStatus::Partial;
                doc.status_reason = Some(format!("VLM-vägen misslyckades: {e}"));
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
        } = env.services.images.process(&img.data, &ctx).await?;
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
        doc.status_reason = Some(format!(
            "{vector_failed} bild(er) kunde inte vektoriseras; originalrastret används"
        ));
    }

    let out = write_doc(env, &work, &sha, doc, &rendered, assets)?;
    Ok(Output {
        images_stored: stored,
        images_reused: reused,
        images_skipped: skipped,
        images_failed: failed,
        images_vector_failed: vector_failed,
        ..out
    })
}

/// Skriver ett `failed`-dokument utan innehåll (källan oläslig, intern panik).
fn failed_output(
    env: &TaskEnv,
    work: &Work,
    sha: Option<&str>,
    reason: &str,
) -> Result<Output, PipelineError> {
    tracing::error!(
        source_path = work.entry.source_path,
        reason,
        "conversion failed"
    );
    let filetype = router::route_for(&work.entry.source_path, b"").filetype;
    let doc = ConvertedDocument::failed(&filetype, Route::Native, reason);
    write_doc(env, work, sha.unwrap_or(""), doc, &[], Vec::new())
}

/// Renderar och skriver `.md` och bygger `doc`-posten.
fn write_doc(
    env: &TaskEnv,
    work: &Work,
    sha: &str,
    mut doc: ConvertedDocument,
    rendered: &[RenderedImage],
    assets: Vec<AssetRecord>,
) -> Result<Output, PipelineError> {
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
    let mtime = format_timestamp(work.entry.mtime);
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
    let md_sha = writer::write(&env.dst, &work.target.md, &content)
        .map_err(io_err(env.dst.join(&work.target.md)))?;
    if doc.status == DocStatus::Failed {
        tracing::warn!(
            source_path,
            reason = doc.status_reason.as_deref().unwrap_or(""),
            "file failed"
        );
    } else {
        tracing::info!(source_path, md = work.target.md, route = doc.route.as_str(), status = ?doc.status, reason = work.reason.as_str(), "file converted");
    }
    let record = DocRecord {
        key: work.id,
        source_path: source_path.clone(),
        source_url,
        md: work.target.md.clone(),
        md_sha256: md_sha,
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
    };
    Ok(Output {
        record,
        assets,
        old_md: work.old_md.clone(),
        pages: u64::from(doc.counts.pages.unwrap_or(0)) + u64::from(doc.counts.slides.unwrap_or(0)),
        images_stored: 0,
        images_reused: 0,
        images_skipped: 0,
        images_failed: 0,
        images_vector_failed: 0,
        elapsed_secs: 0.0,
    })
}
