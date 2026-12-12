//! `docmirror watch` (WP11) med [`MockConverter`] i en Linux-tempkatalog: pollning,
//! inotify, settle, borttagning, spärren mot massborttagning, full avstämning,
//! statusfil och SIGTERM. Pipelinedelarna (`min_age`, `verify_hashes`, `delete_guard`)
//! testas också direkt.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use docmirror::config::{Config, EventsMode};
use docmirror::converters::{BoxFuture, ConverterRegistry, MockConverter};
use docmirror::images::RasterProcessor;
use docmirror::index::{Index, Journal};
use docmirror::invariants;
use docmirror::pipeline::{self, DeleteGuard, PipelineError, RunOptions, Services, Summary};
use docmirror::watch::{self, WatchOptions, WatchOutcome, status::WatchStatus};

struct Env {
    _tmp: tempfile::TempDir,
    src: PathBuf,
    dst: PathBuf,
    config: Config,
}

impl Env {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        fs::create_dir_all(&src).unwrap();
        let mut config = Config {
            state_dir: tmp.path().join("state"),
            workers: 2,
            checkpoint_interval: 2,
            ..Config::default()
        };
        config.watch.poll_interval_secs = 3600;
        config.watch.settle_secs = 0;
        config.watch.events = EventsMode::Off;
        config.watch.event_debounce_ms = 200;
        config.watch.full_reconcile_at = "off".to_owned();
        Self {
            dst: tmp.path().join("dst"),
            _tmp: tmp,
            src,
            config,
        }
    }

    fn write(&self, rel: &str, content: &[u8]) {
        let p = self.src.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, content).unwrap();
    }

    fn opts(&self) -> RunOptions {
        RunOptions {
            src: self.src.to_str().unwrap().to_owned(),
            dst: self.dst.clone(),
            ..RunOptions::default()
        }
    }

    fn convert(&self, mock: &Arc<MockConverter>, opts: RunOptions) -> Summary {
        let s = pipeline::run_blocking(&opts, &self.config, &services(mock.clone())).unwrap();
        assert_invariants(&self.dst);
        s
    }

    fn status(&self) -> WatchStatus {
        let p = self.config.state_dir.join("watch-status.json");
        serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap()
    }
}

fn services(conv: Arc<dyn docmirror::converters::Converter>) -> Services {
    Services {
        converters: ConverterRegistry::single(conv),
        images: Arc::new(RasterProcessor),
    }
}

fn assert_invariants(dst: &Path) {
    if let Err(errors) = invariants::check(dst) {
        panic!("DST invariants violated:\n{}", errors.join("\n"));
    }
}

fn set_mtime(path: &Path, t: SystemTime) {
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

/// En körande `watch` i en egen tråd.
struct Running {
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    handle: std::thread::JoinHandle<Result<WatchOutcome, PipelineError>>,
}

impl Running {
    fn start(env: &Env, conv: Arc<dyn docmirror::converters::Converter>) -> Self {
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let opts = WatchOptions {
            src: env.src.to_str().unwrap().to_owned(),
            dst: env.dst.clone(),
            discard_journal: false,
        };
        let config = env.config.clone();
        let handle = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(watch::run_until(
                &opts,
                &config,
                &services(conv),
                async move {
                    let _ = rx.await;
                    "SIGTERM".to_owned()
                },
            ))
        });
        Self {
            stop: Some(tx),
            handle,
        }
    }

    fn stop(mut self) -> WatchOutcome {
        if let Some(tx) = self.stop.take() {
            let _ = tx.send(());
        }
        self.handle.join().unwrap().unwrap()
    }
}

/// Väntar tills villkoret är sant; ger tiden det tog.
fn wait_for(what: &str, timeout: Duration, cond: impl Fn() -> bool) -> Duration {
    let t0 = Instant::now();
    while !cond() {
        assert!(t0.elapsed() < timeout, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
    t0.elapsed()
}

fn passes(env: &Env) -> u64 {
    fs::read_to_string(env.config.state_dir.join("watch-status.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<WatchStatus>(&t).ok())
        .map(|s| s.passes)
        .unwrap_or(0)
}

/// 11.1: polling hittar en ny fil, och en borttagen fil tas bort (prune).
#[test]
fn wp11_watch_polling_detects_new_and_deleted_files() {
    let mut env = Env::new();
    env.config.watch.poll_interval_secs = 1;
    env.write("a.txt", b"a");
    env.write("dir/b.txt", b"b");
    let mock = Arc::new(MockConverter::new());
    let w = Running::start(&env, mock.clone());
    wait_for("first pass", Duration::from_secs(10), || {
        env.dst.join("dir/b.txt.md").exists()
    });
    let t0 = Instant::now();
    env.write("dir/new.txt", b"ny fil");
    let latency = wait_for("new file via polling", Duration::from_secs(10), || {
        env.dst.join("dir/new.txt.md").exists()
    });
    eprintln!("polling latency: {latency:?}");
    assert!(latency <= Duration::from_secs(3), "{latency:?}");
    fs::remove_file(env.src.join("a.txt")).unwrap();
    wait_for("prune", Duration::from_secs(10), || {
        !env.dst.join("a.txt.md").exists()
    });
    let out = w.stop();
    assert_eq!(out.exit_code(), 0);
    assert!(!out.inotify);
    assert!(out.passes >= 3, "{}", out.passes);
    let idx = Index::load(&env.dst).unwrap();
    assert!(idx.doc_by_source("a.txt").is_none());
    assert!(idx.doc_by_source("dir/new.txt").is_some());
    assert_invariants(&env.dst);
    let st = env.status();
    assert_eq!(st.state, "stopped");
    assert_eq!(st.events, "polling");
    assert!(t0.elapsed() < Duration::from_secs(30));
}

/// 11.3: inotify startar ett pass inom debounce, utan polltidur (en timme).
#[test]
fn wp11_watch_inotify_detects_changes_quickly() {
    let mut env = Env::new();
    env.config.watch.events = EventsMode::On;
    env.write("a.txt", b"a");
    let mock = Arc::new(MockConverter::new());
    let w = Running::start(&env, mock.clone());
    wait_for("first pass", Duration::from_secs(10), || passes(&env) >= 1);
    assert_eq!(env.status().events, "inotify");

    // Ny fil i en ny underkatalog (katalogen får en watch när den skapas).
    let latency = {
        fs::create_dir_all(env.src.join("ny/djup")).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        env.write("ny/djup/c.txt", b"c");
        wait_for("event pass", Duration::from_secs(10), || {
            env.dst.join("ny/djup/c.txt.md").exists()
        })
    };
    eprintln!("inotify latency: {latency:?}");
    assert!(latency < Duration::from_secs(3), "{latency:?}");

    // Ändring i den nya katalogen (efter passet) syns också.
    std::thread::sleep(Duration::from_millis(300));
    mock.reset();
    env.write("ny/djup/c.txt", b"c2 andra versionen");
    wait_for("modify pass", Duration::from_secs(10), || {
        mock.converted().contains(&"ny/djup/c.txt".to_owned())
    });

    // Temporära och dolda filer startar inget pass.
    std::thread::sleep(Duration::from_millis(500));
    let before = passes(&env);
    env.write("~$rapport.docx", b"lock");
    env.write(".dold", b"x");
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(passes(&env), before, "temp/hidden files ignored");

    // Borttagning.
    fs::remove_file(env.src.join("a.txt")).unwrap();
    wait_for("delete pass", Duration::from_secs(10), || {
        !env.dst.join("a.txt.md").exists()
    });
    let out = w.stop();
    assert!(out.inotify);
    assert_eq!(out.exit_code(), 0);
    assert_invariants(&env.dst);
}

/// 11.1: en färsk fil skjuts upp (ingen .md, gammal utdata ligger kvar) och
/// konverteras när den blivit gammal nog, utan polltidur.
#[test]
fn wp11_watch_defers_fresh_files_until_settled() {
    let mut env = Env::new();
    env.config.watch.settle_secs = 2;
    env.write("gammal.txt", b"v1");
    let old = SystemTime::now() - Duration::from_secs(3600);
    set_mtime(&env.src.join("gammal.txt"), old);
    let mock = Arc::new(MockConverter::new());
    // Konvertera först utan settle, så att gammal.txt har utdata.
    env.convert(&mock, env.opts());
    let before = fs::read_to_string(env.dst.join("gammal.txt.md")).unwrap();
    // Ny version (färsk) och en ny fil.
    env.write("gammal.txt", b"v2 ny version");
    env.write("ny.txt", b"ny");
    let t0 = Instant::now();
    let w = Running::start(&env, mock.clone());
    wait_for("first pass", Duration::from_secs(10), || passes(&env) >= 1);
    let st = env.status();
    let first = st.last_pass.unwrap();
    assert_eq!(first.deferred, 2, "{first:?}");
    assert_eq!(first.converted, 0);
    assert!(!env.dst.join("ny.txt.md").exists());
    assert_eq!(
        fs::read_to_string(env.dst.join("gammal.txt.md")).unwrap(),
        before,
        "deferred file keeps its old output"
    );
    wait_for("settled pass", Duration::from_secs(10), || {
        env.dst.join("ny.txt.md").exists()
    });
    let waited = t0.elapsed();
    assert!(waited >= Duration::from_secs(2), "{waited:?}");
    wait_for("status of settled pass", Duration::from_secs(10), || {
        env.status().last_pass.is_some_and(|p| p.converted == 2)
    });
    assert_eq!(env.status().last_pass.unwrap().trigger, "deferred");
    assert_ne!(
        fs::read_to_string(env.dst.join("gammal.txt.md")).unwrap(),
        before
    );
    w.stop();
    assert_invariants(&env.dst);
}

/// Pipelinen: en uppskjuten fil räknas inte som försvunnen, inte ens med prune.
#[test]
fn wp11_pipeline_deferred_file_is_not_vanished() {
    let env = Env::new();
    let mock = Arc::new(MockConverter::new());
    env.write("a.txt", b"a");
    env.convert(&mock, env.opts());
    env.write("a.txt", b"a ny");
    let s = env.convert(
        &mock,
        RunOptions {
            prune: true,
            min_age: Some(Duration::from_secs(60)),
            ..env.opts()
        },
    );
    assert_eq!((s.deferred, s.converted, s.removed_docs), (1, 0, 0));
    let retry = s.deferred_retry_secs.unwrap();
    assert!(retry > 55.0 && retry <= 60.0, "{retry}");
    assert!(env.dst.join("a.txt.md").exists());
    assert!(s.to_human().contains("deferred"));
    let json = serde_json::to_value(&s).unwrap();
    assert_eq!(json["deferred"], 1);
    // Utan settle konverteras den.
    let s = env.convert(&mock, env.opts());
    assert_eq!((s.deferred, s.converted), (0, 1));
}

/// Pipelinen: full avstämning (verify_hashes) hittar en ändring med samma storlek och
/// mtime, som den snabba vägen missar.
#[test]
fn wp11_pipeline_verify_hashes_finds_same_size_and_mtime_change() {
    let env = Env::new();
    let mock = Arc::new(MockConverter::new());
    let t = SystemTime::now() - Duration::from_secs(3600);
    env.write("a.txt", b"aaaa");
    set_mtime(&env.src.join("a.txt"), t);
    env.convert(&mock, env.opts());
    env.write("a.txt", b"bbbb");
    set_mtime(&env.src.join("a.txt"), t);
    assert_eq!(env.convert(&mock, env.opts()).converted, 0, "fast path");
    let s = env.convert(
        &mock,
        RunOptions {
            verify_hashes: true,
            ..env.opts()
        },
    );
    assert_eq!(s.converted, 1);
    assert!(
        fs::read_to_string(env.dst.join("a.txt.md"))
            .unwrap()
            .contains("bbbb")
    );
}

/// Pipelinen: spärren mot massborttagning behåller utdata (och assets) när för många
/// källor försvinner eller SRC är tomt; utan spärr tas de bort.
#[test]
fn wp11_pipeline_delete_guard_keeps_output() {
    let env = Env::new();
    let mock = Arc::new(MockConverter::new());
    for i in 0..10 {
        env.write(&format!("f{i}.txt"), format!("fil {i}").as_bytes());
    }
    env.convert(&mock, env.opts());
    let guard = Some(DeleteGuard {
        max_ratio: 0.2,
        floor: 2,
    });
    let guarded = RunOptions {
        prune: true,
        delete_guard: guard,
        ..env.opts()
    };
    // 2 av 10 försvinner: tillåtet.
    fs::remove_file(env.src.join("f0.txt")).unwrap();
    fs::remove_file(env.src.join("f1.txt")).unwrap();
    let s = env.convert(&mock, guarded.clone());
    assert_eq!((s.removed_docs, s.delete_guard.as_deref()), (2, None));
    // 4 av 8: spärrat.
    for i in 2..6 {
        fs::remove_file(env.src.join(format!("f{i}.txt"))).unwrap();
    }
    let s = env.convert(&mock, guarded.clone());
    assert_eq!(s.removed_docs, 0);
    assert_eq!(s.vanished_kept, 4);
    assert!(s.delete_guard.as_deref().unwrap().contains("4 of 8"));
    assert!(env.dst.join("f2.txt.md").exists());
    assert!(s.to_human().contains("delete guard"));
    // Tomt SRC (avmonterat): spärrat även med andel 1,0.
    for i in 6..10 {
        fs::remove_file(env.src.join(format!("f{i}.txt"))).unwrap();
    }
    let s = env.convert(
        &mock,
        RunOptions {
            delete_guard: Some(DeleteGuard {
                max_ratio: 1.0,
                floor: 100,
            }),
            ..guarded.clone()
        },
    );
    assert_eq!(s.removed_docs, 0);
    assert!(s.delete_guard.as_deref().unwrap().contains("empty"));
    assert_eq!(Index::load(&env.dst).unwrap().docs().count(), 8);
    // En människa kör convert --prune utan spärr.
    let s = env.convert(
        &mock,
        RunOptions {
            prune: true,
            ..env.opts()
        },
    );
    assert_eq!(s.removed_docs, 8);
}

/// 11.1: watch med spärren: en tom SRC tar inte bort något och syns i statusfilen.
#[test]
fn wp11_watch_delete_guard_on_empty_source() {
    let mut env = Env::new();
    env.config.watch.poll_interval_secs = 1;
    for i in 0..3 {
        env.write(&format!("f{i}.txt"), b"x");
    }
    let mock = Arc::new(MockConverter::new());
    let w = Running::start(&env, mock.clone());
    wait_for("first pass", Duration::from_secs(10), || {
        env.dst.join("f2.txt.md").exists()
    });
    for i in 0..3 {
        fs::remove_file(env.src.join(format!("f{i}.txt"))).unwrap();
    }
    wait_for("guarded pass", Duration::from_secs(10), || {
        env.status()
            .last_pass
            .is_some_and(|p| p.delete_guard.is_some())
    });
    w.stop();
    assert!(env.dst.join("f0.txt.md").exists());
    assert_eq!(Index::load(&env.dst).unwrap().docs().count(), 3);
}

/// 11.1: full avstämning med intervall verifierar hashar.
#[test]
fn wp11_watch_full_reconcile_by_interval() {
    let mut env = Env::new();
    env.config.watch.full_reconcile_interval_secs = 1;
    let t = SystemTime::now() - Duration::from_secs(3600);
    env.write("a.txt", b"aaaa");
    set_mtime(&env.src.join("a.txt"), t);
    let mock = Arc::new(MockConverter::new());
    let w = Running::start(&env, mock.clone());
    wait_for("first pass", Duration::from_secs(10), || {
        env.dst.join("a.txt.md").exists()
    });
    env.write("a.txt", b"bbbb");
    set_mtime(&env.src.join("a.txt"), t);
    wait_for("full pass", Duration::from_secs(10), || {
        fs::read_to_string(env.dst.join("a.txt.md"))
            .unwrap()
            .contains("bbbb")
    });
    wait_for("full pass status", Duration::from_secs(10), || {
        env.status().last_full_at.is_some()
    });
    assert!(env.status().next_full_at.is_some());
    w.stop();
}

/// Konverterare som signalerar när den anropas och sedan väntar.
struct SlowConverter {
    inner: Arc<MockConverter>,
    started: Arc<std::sync::atomic::AtomicUsize>,
    delay: Duration,
}

impl docmirror::converters::Converter for SlowConverter {
    fn name(&self) -> &str {
        "slow"
    }

    fn convert<'a>(
        &'a self,
        file: &'a docmirror::converters::SourceFile,
        opts: &'a docmirror::converters::ConvertOptions,
    ) -> BoxFuture<
        'a,
        Result<docmirror::model::ConvertedDocument, docmirror::converters::ConvertError>,
    > {
        Box::pin(async move {
            self.started
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            tokio::time::sleep(self.delay).await;
            self.inner.convert(file, opts).await
        })
    }
}

/// SIGTERM under ett pass: pågående fil blir klar, kontrollpunkt, kod 130; resten tas
/// vid nästa start.
#[test]
fn wp11_watch_sigterm_during_pass_checkpoints() {
    let mut env = Env::new();
    env.config.workers = 1;
    for n in ["a.txt", "b.txt", "c.txt"] {
        env.write(n, n.as_bytes());
    }
    let started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let conv = Arc::new(SlowConverter {
        inner: Arc::new(MockConverter::new()),
        started: started.clone(),
        delay: Duration::from_millis(500),
    });
    let w = Running::start(&env, conv);
    wait_for("conversion started", Duration::from_secs(10), || {
        started.load(std::sync::atomic::Ordering::SeqCst) >= 1
    });
    let out = w.stop();
    assert!(out.interrupted_pass);
    assert_eq!(out.exit_code(), 130);
    let docs = Index::load(&env.dst).unwrap().docs().count();
    assert!((1..3).contains(&docs), "{docs}");
    let journal = Journal::read(&Journal::file_path(&env.config.state_dir)).unwrap();
    assert!(journal.ops.is_empty(), "journal truncated at checkpoint");
    assert_eq!(env.status().state, "stopped");
    assert_invariants(&env.dst);
    // Omstart: resten konverteras.
    let mock = Arc::new(MockConverter::new());
    let w = Running::start(&env, mock.clone());
    wait_for("rest converted", Duration::from_secs(10), || {
        env.dst.join("c.txt.md").exists() && env.dst.join("b.txt.md").exists()
    });
    let out = w.stop();
    assert_eq!(out.exit_code(), 0);
    assert_eq!(Index::load(&env.dst).unwrap().docs().count(), 3);
}

/// Fel i ett pass (SRC saknas tillfälligt) avslutar inte bevakningen.
#[test]
fn wp11_watch_survives_missing_source() {
    let mut env = Env::new();
    env.config.watch.poll_interval_secs = 1;
    let moved = env.src.with_extension("borta");
    fs::rename(&env.src, &moved).unwrap();
    let mock = Arc::new(MockConverter::new());
    let w = Running::start(&env, mock.clone());
    wait_for("failed pass", Duration::from_secs(10), || {
        env.config.state_dir.join("watch-status.json").exists()
            && env.status().consecutive_errors >= 1
    });
    fs::rename(&moved, &env.src).unwrap();
    env.write("a.txt", b"a");
    wait_for("recovered", Duration::from_secs(10), || {
        env.dst.join("a.txt.md").exists()
    });
    wait_for("status reset", Duration::from_secs(10), || {
        env.status().consecutive_errors == 0
    });
    w.stop();
}

/// Den riktiga binären: `watch` startar, skriver status, `healthcheck --watch` är
/// frisk, och SIGTERM mellan passen ger kod 0.
#[cfg(unix)]
#[test]
fn wp11_watch_binary_sigterm_and_healthcheck() {
    let env = Env::new();
    let cfg = env.config.state_dir.with_extension("toml");
    fs::write(
        &cfg,
        format!(
            "state_dir = {:?}\n[watch]\npoll_interval_secs = 1\nsettle_secs = 0\nevents = \"auto\"\n",
            env.config.state_dir.to_str().unwrap()
        ),
    )
    .unwrap();
    let bin = env!("CARGO_BIN_EXE_docmirror");
    let child = std::process::Command::new(bin)
        .args(["--config", cfg.to_str().unwrap(), "watch"])
        .arg(&env.src)
        .arg(&env.dst)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    wait_for("status file", Duration::from_secs(10), || passes(&env) >= 2);
    let hc = std::process::Command::new(bin)
        .args(["--config", cfg.to_str().unwrap(), "healthcheck", "--watch"])
        .output()
        .unwrap();
    assert!(hc.status.success(), "{hc:?}");
    let kill = std::process::Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(kill.success());
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"signal\":\"SIGTERM\""), "{stdout}");
    let hc = std::process::Command::new(bin)
        .args(["--config", cfg.to_str().unwrap(), "healthcheck", "--watch"])
        .output()
        .unwrap();
    assert!(!hc.status.success(), "stopped watch is unhealthy");
    assert!(
        fs::read_dir(env.config.state_dir.join("logs"))
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("watch-")),
        "daily watch log"
    );
}
