//! Append-only-journal i `/state` (FR-14).
//!
//! Format: en JSON-operation per rad i `<state>/journal.jsonl`:
//! `{"op":"upsert","record":{…post…}}` eller `{"op":"remove","key":"<id>"}`.
//!
//! **Hållbarhet (beslut):** varje anrop till [`Journal::append`] eller
//! [`Journal::append_batch`] avslutas med en `fsync` (`sync_data`). En batch ger alltså
//! en `fsync` för alla dess operationer; anroparen väljer batchstorlek (typiskt en batch
//! per färdigt dokument: assets + doc-post).
//!
//! **Avbruten skrivning:** om den sista raden inte går att tolka (avbrott mitt i en
//! skrivning, eller nollfyllnad efter krasch) ignoreras den med en varning och tas bort
//! när journalen öppnas. En otolkbar rad mitt i filen är ett fel.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Index, IndexError, Record};

/// Journalens filnamn i state-katalogen.
pub const JOURNAL_FILE: &str = "journal.jsonl";

/// En journaloperation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum JournalOp {
    /// Lägg till eller ersätt en post.
    Upsert {
        /// Hela posten.
        record: Box<Record>,
    },
    /// Ta bort posten med nyckeln.
    Remove {
        /// Postens nyckel.
        key: String,
    },
}

impl JournalOp {
    /// Bekvämlighet: `Upsert` av en post.
    pub fn upsert(record: impl Into<Record>) -> Self {
        Self::Upsert {
            record: Box::new(record.into()),
        }
    }

    /// Bekvämlighet: `Remove` av en nyckel.
    pub fn remove(key: impl ToString) -> Self {
        Self::Remove {
            key: key.to_string(),
        }
    }
}

impl From<super::DocRecord> for Record {
    fn from(d: super::DocRecord) -> Self {
        Record::Doc(d)
    }
}

impl From<super::AssetRecord> for Record {
    fn from(a: super::AssetRecord) -> Self {
        Record::Asset(a)
    }
}

/// Resultatet av att läsa en journal.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct JournalRead {
    /// Operationerna i ordning.
    pub ops: Vec<JournalOp>,
    /// Sant om en avbruten sista rad ignorerades.
    pub torn_tail: bool,
    /// Antal byte fram till och med den sista giltiga raden (inklusive dess radbrytning).
    pub valid_len: u64,
    /// Sant om den sista giltiga raden saknar avslutande radbrytning.
    pub missing_newline: bool,
}

/// Statistik från [`replay`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReplayStats {
    /// Antal operationer som tillämpades.
    pub applied: usize,
    /// Sant om en avbruten sista rad ignorerades.
    pub torn_tail: bool,
}

/// En öppen journal (läge append).
#[derive(Debug)]
pub struct Journal {
    path: PathBuf,
    file: File,
}

impl Journal {
    /// Journalens sökväg i `state_dir`.
    pub fn file_path(state_dir: &Path) -> PathBuf {
        state_dir.join(JOURNAL_FILE)
    }

    /// Läser och tolkar journalen på `path`. En saknad fil ger en tom journal.
    pub fn read(path: &Path) -> Result<JournalRead, IndexError> {
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(JournalRead::default()),
            Err(err) => return Err(IndexError::io(path, err)),
        };

        // Dela upp i rader med bytepositioner; sista segmentet saknar ev. radbrytning.
        let mut lines: Vec<(usize, usize, bool)> = Vec::new(); // (start, end, has_newline)
        let mut start = 0;
        for (i, b) in bytes.iter().enumerate() {
            if *b == b'\n' {
                lines.push((start, i, true));
                start = i + 1;
            }
        }
        if start < bytes.len() {
            lines.push((start, bytes.len(), false));
        }
        // Index för sista icke-tomma rad.
        let last_content = lines
            .iter()
            .rposition(|(s, e, _)| !bytes[*s..*e].trim_ascii().is_empty());

        let mut out = JournalRead::default();
        for (n, (s, e, has_nl)) in lines.iter().enumerate() {
            let line = &bytes[*s..*e];
            if line.trim_ascii().is_empty() {
                continue;
            }
            match serde_json::from_slice::<JournalOp>(line) {
                Ok(op) => {
                    out.ops.push(op);
                    out.valid_len = (*e + usize::from(*has_nl)) as u64;
                    out.missing_newline = !has_nl;
                }
                Err(err) if Some(n) == last_content => {
                    tracing::warn!(
                        path = %path.display(),
                        line = n + 1,
                        error = %err,
                        "ignoring torn last line in journal"
                    );
                    out.torn_tail = true;
                }
                Err(err) => {
                    return Err(IndexError::Parse {
                        path: path.to_path_buf(),
                        line: n + 1,
                        message: err.to_string(),
                    });
                }
            }
        }
        Ok(out)
    }

    /// Öppnar (eller skapar) journalen i `state_dir`. En avbruten sista rad tas bort och
    /// en saknad avslutande radbrytning läggs till, så att nya rader blir hela.
    pub fn open(state_dir: &Path) -> Result<Self, IndexError> {
        fs::create_dir_all(state_dir).map_err(|e| IndexError::io(state_dir, e))?;
        let path = Self::file_path(state_dir);
        let read = Self::read(&path)?;
        let io_err = |e| IndexError::io(&path, e);
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(io_err)?;
        let len = file.metadata().map_err(io_err)?.len();
        if len != read.valid_len || read.missing_newline {
            file.set_len(read.valid_len).map_err(io_err)?;
            if read.missing_newline {
                file.write_all(b"\n").map_err(io_err)?;
            }
            file.sync_data().map_err(io_err)?;
        }
        Ok(Self { path, file })
    }

    /// Journalens sökväg.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Lägger till en operation och synkar till disk.
    pub fn append(&mut self, op: &JournalOp) -> Result<(), IndexError> {
        self.append_batch(std::slice::from_ref(op))
    }

    /// Lägger till operationerna i en enda skrivning och synkar en gång.
    pub fn append_batch(&mut self, ops: &[JournalOp]) -> Result<(), IndexError> {
        let mut buf = Vec::new();
        for op in ops {
            serde_json::to_writer(&mut buf, op).map_err(|e| IndexError::Parse {
                path: self.path.clone(),
                line: 0,
                message: e.to_string(),
            })?;
            buf.push(b'\n');
        }
        let io_err = |e| IndexError::io(&self.path, e);
        self.file.write_all(&buf).map_err(io_err)?;
        self.file.sync_data().map_err(io_err)
    }

    /// Tömmer journalen (efter en lyckad snapshot) och synkar.
    pub fn truncate(&mut self) -> Result<(), IndexError> {
        let io_err = |e| IndexError::io(&self.path, e);
        self.file.set_len(0).map_err(io_err)?;
        self.file.sync_data().map_err(io_err)
    }
}

/// Spelar upp journalen på `path` ovanpå `index` (idempotent, se
/// [`Index::apply_replay`]). En saknad journal är inget fel.
pub fn replay(path: &Path, index: &mut Index) -> Result<ReplayStats, IndexError> {
    let read = Journal::read(path)?;
    for op in &read.ops {
        index.apply_replay(op)?;
    }
    Ok(ReplayStats {
        applied: read.ops.len(),
        torn_tail: read.torn_tail,
    })
}
