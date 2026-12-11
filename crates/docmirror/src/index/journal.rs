//! Append-only-journal i `/state` (FR-14).
//!
//! Format: en JSON-operation per rad i `<state>/journal.jsonl`:
//! `{"op":"upsert","record":{…post…}}` eller `{"op":"remove","key":"<id>"}`.
//!
//! **Huvud (granskningsfix 4, 2026-12-11):** den första raden är
//! `{"op":"header","dst_id":"<id>"}` med målträdets identitet (`dst_id` i `_meta`-posten).
//! [`crate::index::IndexStore::open`] vägrar spela upp en journal vars `dst_id` inte är
//! målträdets (en `state`-volym som delas av två `DST`), utom med `--discard-journal`.
//! Journaler från äldre versioner saknar huvud; se [`JournalOwner`].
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

/// Journalens första rad: vilket `DST` den hör till.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct HeaderLine {
    op: String,
    dst_id: String,
}

const HEADER_OP: &str = "header";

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
    /// `dst_id` ur huvudet (första raden), om journalen har ett.
    pub dst_id: Option<String>,
    /// Operationerna i ordning.
    pub ops: Vec<JournalOp>,
    /// Sant om en avbruten sista rad ignorerades.
    pub torn_tail: bool,
    /// Antal byte fram till och med den sista giltiga raden (inklusive dess radbrytning).
    pub valid_len: u64,
    /// Sant om den sista giltiga raden saknar avslutande radbrytning.
    pub missing_newline: bool,
}

/// Vems journalen är, jämfört med målträdets `dst_id` ([`JournalRead::owner`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalOwner {
    /// Inga operationer att spela upp (saknad eller tom journal).
    Empty,
    /// Journalens `dst_id` är målträdets.
    Same,
    /// Journal utan huvud (äldre version) mot ett `DST` som inte heller har `dst_id`:
    /// godtas, eftersom de skrevs av samma (äldre) version.
    Legacy,
    /// Journalen hör till ett annat `DST`.
    Foreign {
        /// Journalens `dst_id` (`None` för en journal utan huvud).
        journal: Option<String>,
    },
}

impl JournalRead {
    /// Avgör om journalen får spelas upp i ett `DST` med `dst_id` (ur `_meta`).
    ///
    /// - inga operationer → [`JournalOwner::Empty`];
    /// - samma `dst_id` → [`JournalOwner::Same`];
    /// - journal utan huvud och `DST` utan `dst_id` → [`JournalOwner::Legacy`];
    /// - allt annat (olika id, journal med id mot `DST` utan id, journal utan id mot `DST`
    ///   med id) → [`JournalOwner::Foreign`]. Ett `DST` får alltid sitt `dst_id` skrivet
    ///   till `_index.jsonl` innan journalen får ett huvud med det, så en journal med id
    ///   mot ett `DST` utan id hör till ett annat `DST`.
    pub fn owner(&self, dst_id: Option<&str>) -> JournalOwner {
        if self.ops.is_empty() {
            return JournalOwner::Empty;
        }
        match (self.dst_id.as_deref(), dst_id) {
            (Some(j), Some(d)) if j == d => JournalOwner::Same,
            (None, None) => JournalOwner::Legacy,
            (j, _) => JournalOwner::Foreign {
                journal: j.map(str::to_owned),
            },
        }
    }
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
    dst_id: String,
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
        let mut first = true;
        for (n, (s, e, has_nl)) in lines.iter().enumerate() {
            let line = &bytes[*s..*e];
            if line.trim_ascii().is_empty() {
                continue;
            }
            if std::mem::take(&mut first)
                && let Ok(h) = serde_json::from_slice::<HeaderLine>(line)
                && h.op == HEADER_OP
            {
                out.dst_id = Some(h.dst_id);
                out.valid_len = (*e + usize::from(*has_nl)) as u64;
                out.missing_newline = !has_nl;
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

    /// Öppnar (eller skapar) journalen i `state_dir` för målträdet `dst_id`.
    ///
    /// Har journalen ett annat (eller inget) huvud töms den och får ett nytt huvud;
    /// anroparen ([`crate::index::IndexStore::open`]) har då redan spelat upp och sparat
    /// operationerna, eller medvetet kastat dem. Annars tas en avbruten sista rad bort och
    /// en saknad avslutande radbrytning läggs till, så att nya rader blir hela.
    pub fn open(state_dir: &Path, dst_id: &str) -> Result<Self, IndexError> {
        fs::create_dir_all(state_dir).map_err(|e| IndexError::io(state_dir, e))?;
        let path = Self::file_path(state_dir);
        let read = Self::read(&path)?;
        let io_err = |e| IndexError::io(&path, e);
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(io_err)?;
        let mut journal = Self {
            path: path.clone(),
            file,
            dst_id: dst_id.to_owned(),
        };
        if read.dst_id.as_deref() != Some(dst_id) {
            journal.truncate()?;
            return Ok(journal);
        }
        let len = journal.file.metadata().map_err(io_err)?.len();
        if len != read.valid_len || read.missing_newline {
            journal.file.set_len(read.valid_len).map_err(io_err)?;
            if read.missing_newline {
                journal.file.write_all(b"\n").map_err(io_err)?;
            }
            journal.file.sync_data().map_err(io_err)?;
        }
        Ok(journal)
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

    /// Tömmer journalen (efter en lyckad snapshot), skriver huvudet och synkar.
    pub fn truncate(&mut self) -> Result<(), IndexError> {
        let io_err = |e| IndexError::io(&self.path, e);
        self.file.set_len(0).map_err(io_err)?;
        let header = HeaderLine {
            op: HEADER_OP.to_owned(),
            dst_id: self.dst_id.clone(),
        };
        let mut line = serde_json::to_vec(&header).map_err(|e| IndexError::Parse {
            path: self.path.clone(),
            line: 0,
            message: e.to_string(),
        })?;
        line.push(b'\n');
        self.file.write_all(&line).map_err(io_err)?;
        self.file.sync_data().map_err(io_err)
    }
}

/// Spelar upp journalen på `path` ovanpå `index` (idempotent, se
/// [`Index::apply_replay`]) utan kontroll av huvudet. En saknad journal är inget fel.
#[cfg(test)]
pub fn replay(path: &Path, index: &mut Index) -> Result<ReplayStats, IndexError> {
    let read = Journal::read(path)?;
    replay_read(&read, index)
}

/// Spelar upp en redan läst journal.
pub fn replay_read(read: &JournalRead, index: &mut Index) -> Result<ReplayStats, IndexError> {
    for op in &read.ops {
        index.apply_replay(op)?;
    }
    Ok(ReplayStats {
        applied: read.ops.len(),
        torn_tail: read.torn_tail,
    })
}
