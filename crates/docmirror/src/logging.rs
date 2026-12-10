//! Loggning med `tracing`: till stdout (JSON-rader eller text) och, under en
//! `convert`-körning, som JSON-rader till `<state>/logs/run-<tidpunkt>.jsonl` (FR-20).
//!
//! Filloggen är ett eget `tracing`-lager vars skrivare pekar på en global, utbytbar fil
//! ([`start_run_log`]). Utan aktiv körlogg kastas filutdata. Så fångas alla händelser
//! (även varningar från `paths`, `crawler` m.fl.) utan att loggningen behöver initieras
//! om när `state_dir` blivit känd.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::cli::LogFormat;

static SINK: Mutex<Option<(u64, File)>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(1);

/// Skrivare för körloggen (en `MakeWriter` för `tracing-subscriber`).
#[derive(Debug, Clone, Copy, Default)]
pub struct RunLog;

/// Skrivhandtag mot den aktiva körloggen.
#[derive(Debug)]
pub struct RunLogWriter;

impl Write for RunLogWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Ok(mut guard) = SINK.lock()
            && let Some((_, file)) = guard.as_mut()
        {
            file.write_all(buf)?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Ok(mut guard) = SINK.lock()
            && let Some((_, file)) = guard.as_mut()
        {
            file.flush()?;
        }
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for RunLog {
    type Writer = RunLogWriter;

    fn make_writer(&'a self) -> Self::Writer {
        RunLogWriter
    }
}

/// Håller körloggen öppen; stänger den när värdet släpps.
#[derive(Debug)]
pub struct RunLogGuard {
    generation: u64,
    path: PathBuf,
}

impl RunLogGuard {
    /// Loggfilens sökväg.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for RunLogGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = SINK.lock()
            && guard.as_ref().is_some_and(|(g, _)| *g == self.generation)
            && let Some((_, file)) = guard.take()
        {
            let _ = file.sync_all();
        }
    }
}

/// Öppnar (skapar) körloggen `path` och leder filloggen dit.
pub fn start_run_log(path: &Path) -> io::Result<RunLogGuard> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut guard) = SINK.lock() {
        *guard = Some((generation, file));
    }
    Ok(RunLogGuard {
        generation,
        path: path.to_path_buf(),
    })
}

/// Initierar loggningen: stdout i valt format och körloggen som JSON.
pub fn init(format: LogFormat, level: tracing::Level) {
    let filter = tracing_subscriber::filter::LevelFilter::from_level(level);
    let json_stdout = (format == LogFormat::Json).then(|| {
        tracing_subscriber::fmt::layer()
            .json()
            .with_writer(io::stdout)
    });
    let text_stdout = (format == LogFormat::Text)
        .then(|| tracing_subscriber::fmt::layer().with_writer(io::stdout));
    let file = tracing_subscriber::fmt::layer()
        .json()
        .with_ansi(false)
        .with_writer(RunLog);
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(json_stdout)
        .with(text_stdout)
        .with(file)
        .try_init();
}
