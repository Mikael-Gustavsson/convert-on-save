//! `docmirror watch SRC DST` (WP11): långlivad bevakning som kör samma inkrementella
//! pass som `convert` ([`pipeline::run_until`]) när ett polltidur, en filhändelse eller
//! schemat säger till. Underlag: `docs/utredning-bevakning.md`.
//!
//! - **Första passet** körs direkt vid start; sedan ett pass `poll_interval_secs` efter
//!   förra passets slut, eller tidigare vid filhändelser ([`events`], inotify där
//!   filsystemet stöder det, [`mountinfo`]) efter `event_debounce_ms`.
//! - **Settle:** filer vars mtime är yngre än `settle_secs` skjuts upp
//!   ([`RunOptions::min_age`]); ett nytt pass schemaläggs när den första är gammal nog.
//! - **Sammanslagning:** passen körs aldrig parallellt; utlösare under ett pass ger högst
//!   ett pass efteråt ([`scheduler`]).
//! - **Full avstämning** (SHA-256 av alla filer, [`RunOptions::verify_hashes`]) dagligen
//!   kl. `full_reconcile_at` lokal tid ([`tz`], miljövariabeln `TZ`) eller med fast
//!   intervall. Ersätter den nattliga timern.
//! - **Spärr mot massborttagning** ([`DeleteGuard`]) i varje pass med `prune`.
//! - **SIGTERM/SIGINT:** mellan passen avslutas processen direkt (kod 0); under ett pass
//!   som i `convert` (pågående filer får `shutdown_grace_secs`, kontrollpunkt) med kod 130.
//! - **Fel:** `SRC` saknas eller går inte att läsa, en tjänst svarar inte, eller ett
//!   reserverat namn i `SRC`: passet loggas som fel och görs om vid nästa utlösare. Fel i
//!   `DST`, index eller journal avslutar processen (kod 1).
//! - **Loggar:** en körlogg per dygn (`<state>/logs/watch-<datum>.jsonl`, UTC-datum) i
//!   stället för en per pass, och en statusrad (`watch pass finished`) per pass.
//! - **Statusfil** ([`status`], `watch.status_file`): senaste passet och ett hjärtslag
//!   (var 30:e sekund, även under långa pass) för `docmirror healthcheck --watch`.

pub mod events;
pub mod mountinfo;
pub mod scheduler;
pub mod status;
pub mod tz;

use std::future::{Future, poll_fn};
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::task::Poll;
use std::time::{Duration, Instant, SystemTime};

use tokio::sync::mpsc;

use crate::config::{Config, EventsMode, WatchConfig};
use crate::crawler::Filters;
use crate::index::format_timestamp;
use crate::paths;
use crate::pipeline::{self, DeleteGuard, PipelineError, RunOptions, Services, Summary};

use events::{EventSource, FsSignal};
use mountinfo::InotifySupport;
use scheduler::{PassKind, Scheduler};
use status::{PassStatus, WatchStatus};
use tz::TimeZone;

/// Hjärtslag i statusfilen (högst så här ofta, och minst en gång per pass).
const HEARTBEAT: Duration = Duration::from_secs(30);

/// Flaggor för `watch`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WatchOptions {
    /// `SRC` (sökväg eller `file://`).
    pub src: String,
    /// `DST`.
    pub dst: PathBuf,
    /// Kasta en främmande journal (bara första passet).
    pub discard_journal: bool,
}

/// Resultatet när bevakningen avslutas ordnat.
#[derive(Debug, Clone, Default)]
pub struct WatchOutcome {
    /// Antal pass.
    pub passes: u64,
    /// Signalen som avslutade bevakningen.
    pub signal: Option<String>,
    /// Signalen kom under ett pass (som avbröts med kontrollpunkt).
    pub interrupted_pass: bool,
    /// Om inotify var aktivt vid slutet.
    pub inotify: bool,
    /// Sammanfattningen av det senaste lyckade passet.
    pub last: Option<Summary>,
}

impl WatchOutcome {
    /// Slutkod: 130 om ett pass avbröts, annars 0.
    pub fn exit_code(&self) -> u8 {
        if self.interrupted_pass { 130 } else { 0 }
    }
}

/// Fel som inte avslutar bevakningen: passet görs om vid nästa utlösare.
pub fn is_transient(e: &PipelineError) -> bool {
    matches!(
        e,
        PipelineError::SourceNotDir(_)
            | PipelineError::Crawl(_)
            | PipelineError::Unavailable(_)
            | PipelineError::Path(_)
    )
}

/// Kör `watch` i en egen tokio-körtid; SIGTERM/SIGINT avslutar.
pub fn run_blocking(
    opts: &WatchOptions,
    config: &Config,
    services: &Services,
) -> Result<WatchOutcome, PipelineError> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(config.workers.clamp(1, 64))
        .enable_all()
        .build()
        .map_err(PipelineError::Runtime)?;
    // Signalhanterarna installeras inne i körtiden (tokio kräver det).
    rt.block_on(async { run_until(opts, config, services, pipeline::shutdown_signal()).await })
}

/// Nästa fulla avstämning: (monoton tid, väggtid).
fn next_full(
    cfg: &WatchConfig,
    tz: &TimeZone,
    wall: SystemTime,
    now: Instant,
) -> Option<(Instant, SystemTime)> {
    if cfg.full_reconcile_interval_secs > 0 {
        let d = Duration::from_secs(cfg.full_reconcile_interval_secs);
        return Some((now + d, wall + d));
    }
    let (h, m) = cfg.reconcile_time().ok().flatten()?;
    let at = tz.next_daily(wall, h, m);
    let d = at.duration_since(wall).unwrap_or_default();
    Some((now + d, at))
}

/// Väljer händelsekälla enligt `watch.events` och filsystemet under `SRC`.
fn start_events(
    root: &Path,
    config: &Config,
    tx: mpsc::UnboundedSender<FsSignal>,
) -> Result<Option<EventSource>, PipelineError> {
    let mode = config.watch.events;
    if mode == EventsMode::Off {
        tracing::info!("file events off (watch.events = off); polling only");
        return Ok(None);
    }
    let mount = mountinfo::detect(root);
    let (fstype, support) = match &mount {
        Some(m) => (m.fstype.clone(), mountinfo::support_for(&m.fstype)),
        None => ("unknown".to_owned(), InotifySupport::Unknown),
    };
    if mode == EventsMode::Auto && support != InotifySupport::Yes {
        tracing::info!(
            fstype,
            "file system under SRC gives no reliable inotify events (network, 9p/Windows path, fuse); polling only"
        );
        return Ok(None);
    }
    if support != InotifySupport::Yes {
        tracing::warn!(
            fstype,
            "watch.events = on although the file system may not deliver events; polling stays active"
        );
    }
    let filters = Filters::from_config(config)?;
    match events::start(root, filters, tx) {
        Ok(src) => {
            tracing::info!(fstype, watches = src.watches, "inotify active");
            Ok(Some(src))
        }
        Err(e) => {
            let hint = if events::is_limit_error(&e) {
                " (raise fs.inotify.max_user_watches on the host)"
            } else {
                ""
            };
            tracing::warn!(error = %e, fstype, "cannot start inotify{hint}; falling back to polling");
            Ok(None)
        }
    }
}

/// Dygnslogg: byter fil när UTC-datumet ändras.
struct DailyLog {
    dir: PathBuf,
    current: Option<(String, crate::logging::RunLogGuard)>,
}

impl DailyLog {
    fn rotate(&mut self) {
        let date: String = format_timestamp(SystemTime::now())
            .chars()
            .take(10)
            .collect();
        if self.current.as_ref().is_some_and(|(d, _)| *d == date) {
            return;
        }
        let path = self.dir.join(format!("watch-{date}.jsonl"));
        match crate::logging::start_run_log(&path) {
            Ok(g) => self.current = Some((date, g)),
            Err(e) => tracing::warn!(path = %path.display(), error = %e, "cannot open watch log"),
        }
    }

    fn path(&self) -> Option<&Path> {
        self.current.as_ref().map(|(_, g)| g.path())
    }
}

/// Statusfilen (om påslagen).
struct StatusWriter {
    path: Option<PathBuf>,
    status: WatchStatus,
}

impl StatusWriter {
    fn write(&mut self) {
        self.status.beat(SystemTime::now());
        if let Some(p) = &self.path
            && let Err(e) = self.status.write(p)
        {
            tracing::warn!(path = %p.display(), error = %e, "cannot write watch status");
        }
    }
}

/// Vad som väckte loopen.
enum Wake {
    Shutdown(String),
    Signal(Option<FsSignal>),
    Timer,
    PassDone(Box<Result<Summary, PipelineError>>),
}

/// Händelsekällans tillstånd.
struct Events {
    rx: Option<mpsc::UnboundedReceiver<FsSignal>>,
    source: Option<EventSource>,
}

impl Events {
    fn active(&self) -> bool {
        self.source.is_some()
    }

    fn handle(&mut self, sig: Option<FsSignal>, sched: &mut Scheduler) {
        match sig {
            Some(FsSignal::Changed) => sched.on_event(Instant::now()),
            Some(FsSignal::Overflow) => {
                tracing::warn!("inotify queue overflow; events were lost, running a pass now");
                sched.on_overflow();
            }
            Some(FsSignal::Failed(reason)) => {
                tracing::warn!(reason, "file events stopped; falling back to polling");
                self.source = None;
                self.rx = None;
                sched.on_overflow();
            }
            None => {
                self.source = None;
                self.rx = None;
            }
        }
    }

    fn poll_recv(&mut self, cx: &mut std::task::Context<'_>) -> Poll<Option<FsSignal>> {
        match self.rx.as_mut() {
            Some(rx) => rx.poll_recv(cx),
            None => Poll::Pending,
        }
    }
}

/// Kör `watch` tills `shutdown` blir klar (värdet är signalens namn).
pub async fn run_until(
    opts: &WatchOptions,
    config: &Config,
    services: &Services,
    shutdown: impl Future<Output = String>,
) -> Result<WatchOutcome, PipelineError> {
    let mut shutdown = pin!(shutdown);
    let wcfg = &config.watch;
    let src = paths::parse_source_root(&opts.src)?;
    let poll_interval = Duration::from_secs(wcfg.poll_interval_secs.max(1));
    let debounce = Duration::from_millis(wcfg.event_debounce_ms.max(1));
    let settle = Duration::from_secs(wcfg.settle_secs);
    let guard = DeleteGuard {
        max_ratio: wcfg.max_delete_ratio,
        floor: wcfg.max_delete_floor,
    };

    let mut log = DailyLog {
        dir: config.state_dir.join("logs"),
        current: None,
    };
    log.rotate();

    let tz = TimeZone::from_env();
    let (tx, rx) = mpsc::unbounded_channel();
    let mut events = Events {
        source: start_events(&src, config, tx)?,
        rx: Some(rx),
    };
    if !events.active() {
        events.rx = None;
    }

    let mut sched = Scheduler::new(Instant::now(), poll_interval, debounce);
    let mut full_wall = None;
    if let Some((at, wall)) = next_full(wcfg, &tz, SystemTime::now(), Instant::now()) {
        sched.set_next_full(Some(at));
        full_wall = Some(wall);
    }
    tracing::info!(
        src = %src.display(),
        dst = %opts.dst.display(),
        poll_interval_secs = poll_interval.as_secs(),
        settle_secs = settle.as_secs(),
        events = if events.active() { "inotify" } else { "polling" },
        prune = wcfg.prune,
        time_zone = tz.description,
        next_full_reconcile = full_wall.map(format_timestamp),
        log = log.path().map(|p| p.display().to_string()),
        "watch started"
    );

    let mut st = StatusWriter {
        path: wcfg.status_path(&config.state_dir),
        status: WatchStatus {
            version: 1,
            docmirror: env!("CARGO_PKG_VERSION").to_owned(),
            started_at: format_timestamp(SystemTime::now()),
            stale_after_secs: (3 * poll_interval.as_secs()).max(300),
            state: "idle".to_owned(),
            events: if events.active() {
                "inotify"
            } else {
                "polling"
            }
            .to_owned(),
            next_full_at: full_wall.map(format_timestamp),
            ..WatchStatus::default()
        },
    };
    st.write();

    let (stop_tx, _) = tokio::sync::watch::channel::<Option<String>>(None);
    let mut outcome = WatchOutcome::default();
    let mut next_beat = Instant::now() + HEARTBEAT;
    let mut first = true;

    loop {
        let now = Instant::now();
        if let Some((kind, trigger)) = sched.take_due(now) {
            log.rotate();
            outcome.passes += 1;
            st.status.state = "running".to_owned();
            st.write();
            next_beat = Instant::now() + HEARTBEAT;
            let run_opts = RunOptions {
                src: opts.src.clone(),
                dst: opts.dst.clone(),
                prune: wcfg.prune,
                discard_journal: opts.discard_journal && first,
                min_age: (!settle.is_zero()).then_some(settle),
                verify_hashes: kind == PassKind::Full,
                delete_guard: Some(guard),
                external_log: true,
                ..RunOptions::default()
            };
            first = false;
            tracing::info!(
                pass = outcome.passes,
                kind = kind.as_str(),
                trigger = trigger.as_str(),
                "watch pass started"
            );
            let started_wall = SystemTime::now();
            let mut rx_stop = stop_tx.subscribe();
            let stop = async move {
                loop {
                    if let Some(s) = rx_stop.borrow_and_update().clone() {
                        return s;
                    }
                    if rx_stop.changed().await.is_err() {
                        std::future::pending::<()>().await;
                    }
                }
            };
            let mut pass = pin!(pipeline::run_until(&run_opts, config, services, stop));
            let mut stopping = false;
            let result = loop {
                let beat = tokio::time::sleep_until(tokio::time::Instant::from_std(next_beat));
                let mut beat = pin!(beat);
                let wake = poll_fn(|cx| {
                    if let Poll::Ready(r) = pass.as_mut().poll(cx) {
                        return Poll::Ready(Wake::PassDone(Box::new(r)));
                    }
                    if !stopping && let Poll::Ready(s) = shutdown.as_mut().poll(cx) {
                        return Poll::Ready(Wake::Shutdown(s));
                    }
                    if let Poll::Ready(sig) = events.poll_recv(cx) {
                        return Poll::Ready(Wake::Signal(sig));
                    }
                    if beat.as_mut().poll(cx).is_ready() {
                        return Poll::Ready(Wake::Timer);
                    }
                    Poll::Pending
                })
                .await;
                match wake {
                    Wake::PassDone(r) => break *r,
                    Wake::Shutdown(s) => {
                        stopping = true;
                        outcome.signal = Some(s.clone());
                        let _ = stop_tx.send(Some(s));
                    }
                    Wake::Signal(sig) => events.handle(sig, &mut sched),
                    Wake::Timer => {
                        st.write();
                        next_beat = Instant::now() + HEARTBEAT;
                    }
                }
            };
            let finished = Instant::now();
            let mut pass_status = PassStatus {
                kind: kind.as_str().to_owned(),
                trigger: trigger.as_str().to_owned(),
                started_at: format_timestamp(started_wall),
                finished_at: format_timestamp(SystemTime::now()),
                elapsed_secs: SystemTime::now()
                    .duration_since(started_wall)
                    .unwrap_or_default()
                    .as_secs_f64(),
                ..PassStatus::default()
            };
            let mut retry = None;
            match result {
                Ok(summary) => {
                    pass_status.files = summary.files;
                    pass_status.converted = summary.converted;
                    pass_status.unchanged = summary.unchanged;
                    pass_status.deferred = summary.deferred;
                    pass_status.removed_docs = summary.removed_docs;
                    pass_status.failed = summary.failed.len();
                    pass_status.delete_guard = summary.delete_guard.clone();
                    retry = summary.deferred_retry_secs.map(Duration::from_secs_f64);
                    st.status.consecutive_errors = 0;
                    if kind == PassKind::Full && summary.interrupted.is_none() {
                        st.status.last_full_at = Some(pass_status.finished_at.clone());
                    }
                    tracing::info!(
                        pass = outcome.passes,
                        kind = kind.as_str(),
                        trigger = trigger.as_str(),
                        files = summary.files,
                        converted = summary.converted,
                        unchanged = summary.unchanged,
                        deferred = summary.deferred,
                        removed_docs = summary.removed_docs,
                        failed = summary.failed.len(),
                        delete_guard = summary.delete_guard,
                        elapsed_secs = summary.elapsed_secs,
                        events = if events.active() {
                            "inotify"
                        } else {
                            "polling"
                        },
                        "watch pass finished"
                    );
                    let interrupted = summary.interrupted.is_some();
                    outcome.last = Some(summary);
                    if interrupted {
                        outcome.interrupted_pass = true;
                        st.status.last_pass = Some(pass_status);
                        st.status.state = "stopped".to_owned();
                        st.write();
                        outcome.inotify = events.active();
                        tracing::warn!("watch stopped during a pass; checkpoint written");
                        return Ok(outcome);
                    }
                }
                Err(e) if is_transient(&e) && !stopping => {
                    tracing::error!(error = %e, pass = outcome.passes, "watch pass failed; retrying at the next trigger");
                    pass_status.error = Some(e.to_string());
                    st.status.consecutive_errors += 1;
                }
                Err(e) => {
                    pass_status.error = Some(e.to_string());
                    st.status.last_pass = Some(pass_status);
                    st.status.state = "stopped".to_owned();
                    st.write();
                    if stopping && is_transient(&e) {
                        return Ok(outcome);
                    }
                    return Err(e);
                }
            }
            st.status.passes = outcome.passes;
            st.status.last_pass = Some(pass_status);
            sched.pass_finished(finished, retry);
            // Nästa fulla avstämning: efter ett fullt pass, och räknas om (väggklockan)
            // så länge den inte är förfallen.
            if (kind == PassKind::Full || sched.next_full().is_some_and(|t| t > Instant::now()))
                && let Some((at, wall)) = next_full(wcfg, &tz, SystemTime::now(), Instant::now())
            {
                sched.set_next_full(Some(at));
                st.status.next_full_at = Some(format_timestamp(wall));
            }
            st.status.state = "idle".to_owned();
            st.status.events = if events.active() {
                "inotify"
            } else {
                "polling"
            }
            .to_owned();
            st.write();
            next_beat = Instant::now() + HEARTBEAT;
            if stopping {
                // Signalen kom när passet ändå höll på att bli klart.
                outcome.inotify = events.active();
                st.status.state = "stopped".to_owned();
                st.write();
                return Ok(outcome);
            }
            continue;
        }

        // Vänta på nästa utlösare.
        let deadline = sched.next_wakeup().min(next_beat);
        let sleep = tokio::time::sleep_until(tokio::time::Instant::from_std(deadline));
        let mut sleep = pin!(sleep);
        let wake = poll_fn(|cx| {
            if let Poll::Ready(s) = shutdown.as_mut().poll(cx) {
                return Poll::Ready(Wake::Shutdown(s));
            }
            if let Poll::Ready(sig) = events.poll_recv(cx) {
                return Poll::Ready(Wake::Signal(sig));
            }
            if sleep.as_mut().poll(cx).is_ready() {
                return Poll::Ready(Wake::Timer);
            }
            Poll::Pending
        })
        .await;
        match wake {
            Wake::Shutdown(s) => {
                tracing::info!(signal = s, passes = outcome.passes, "watch stopped");
                outcome.signal = Some(s);
                outcome.inotify = events.active();
                st.status.state = "stopped".to_owned();
                st.write();
                return Ok(outcome);
            }
            Wake::Signal(sig) => events.handle(sig, &mut sched),
            Wake::Timer | Wake::PassDone(_) => {
                if Instant::now() >= next_beat {
                    st.write();
                    next_beat = Instant::now() + HEARTBEAT;
                }
            }
        }
    }
}
