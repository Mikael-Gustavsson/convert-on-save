//! `_index.jsonl` (nyckel-värdetabell), append-only-journal i `/state`, avstämning
//! vid start och generering av slumpade ID:n (128 bitar, Crockford base32).
//!
//! Översikt:
//! - [`Id`]: slumpade id:n och asset-sökvägar (FR-12).
//! - [`Record`] med [`MetaRecord`], [`DocRecord`], [`AssetRecord`]: posterna (FR-13).
//! - [`Index`]: minnesbilden med uppslagningar (källsökväg, `.md`, deduplicering),
//!   referensräkning av assets och deterministisk, atomisk snapshot till `_index.jsonl`.
//! - [`Journal`] och [`IndexStore`]: ändringar mellan kontrollpunkter, återuppspelning
//!   efter avbrott (FR-14).
//! - [`reconcile`]: plan + utförande av avstämningen mot `DST` vid start (FR-14).
//!
//! Typiskt flöde vid start: [`IndexStore::open`] (läser snapshot, spelar upp journalen)
//! → [`reconcile::plan`] → [`reconcile::apply`] → [`IndexStore::checkpoint`].

mod id;
mod journal;
pub mod reconcile;
mod record;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

pub use id::{ALPHABET, Id, IdError};
pub use journal::{JOURNAL_FILE, Journal, JournalOp, JournalOwner, JournalRead, ReplayStats};
pub use record::{
    AssetKind, AssetMode, AssetRecord, AssetStatus, DocRecord, DocStatus, META_KEY, MetaRecord,
    Record, Route, SCHEMA_VERSION, TOOL_NAME, format_mtime, format_timestamp,
};

use crate::fsio;
use crate::paths::{self, ASSETS_DIR, INDEX_FILE};
use record::RecordRef;

/// Fel i indexet och journalen.
#[derive(Debug, Error)]
pub enum IndexError {
    /// I/O-fel.
    #[error("I/O error on {path}: {source}")]
    Io {
        /// Filen eller katalogen.
        path: PathBuf,
        /// Underliggande fel.
        source: io::Error,
    },
    /// En rad gick inte att tolka.
    #[error("{path}:{line}: {message}")]
    Parse {
        /// Filen.
        path: PathBuf,
        /// Radnummer (från 1).
        line: usize,
        /// Beskrivning.
        message: String,
    },
    /// Indexet har ett schema som den här versionen inte kan läsa.
    #[error(
        "unsupported index schema {found} (this docmirror supports schema {SCHEMA_VERSION}); upgrade docmirror or rebuild the target"
    )]
    UnsupportedSchema {
        /// Schemat i filen.
        found: u64,
    },
    /// Indexfilen saknar `meta`-post.
    #[error("index has records but no `_meta` record")]
    MissingMeta,
    /// Samma nyckel förekommer två gånger, eller ett id används av både doc och asset.
    #[error("duplicate key `{0}`")]
    DuplicateKey(String),
    /// Två dokument har samma `source_path`.
    #[error("source path `{path}` already belongs to document {existing}")]
    DuplicateSourcePath {
        /// Källsökvägen.
        path: String,
        /// Dokumentet som redan har den.
        existing: Id,
    },
    /// Två dokument har samma `md`.
    #[error("target `{path}` already belongs to document {existing}")]
    DuplicateMd {
        /// Målsökvägen.
        path: String,
        /// Dokumentet som redan har den.
        existing: Id,
    },
    /// En sökväg i en post är inte en säker relativ sökväg (eller en asset ligger utanför `_assets/`).
    #[error("record {key}: unsafe path `{path}`")]
    UnsafePath {
        /// Postens nyckel.
        key: String,
        /// Sökvägen.
        path: String,
    },
    /// Ogiltig nyckel.
    #[error("invalid key `{0}`")]
    InvalidKey(String),
    /// Assetet refereras fortfarande av dokument.
    #[error("asset {key} is still referenced by {refs} document(s)")]
    AssetInUse {
        /// Assetets id.
        key: Id,
        /// Antal dokument som refererar det.
        refs: usize,
    },
    /// Journalen i `state_dir` hör till ett annat `DST` (granskningsfix 4).
    #[error(
        "journal {path} belongs to another target (journal dst_id {journal}, this target has dst_id {target}); use one state directory (volume) per DST, or run convert with --discard-journal to drop the foreign journal"
    )]
    ForeignJournal {
        /// Journalens sökväg.
        path: PathBuf,
        /// Journalens `dst_id`.
        journal: String,
        /// Målträdets `dst_id`.
        target: String,
    },
}

impl IndexError {
    /// Sant för fel som gör `DST`, indexet eller journalen oanvändbara (I/O, tolkning,
    /// främmande journal); falskt för en enskild post som bryter mot invarianterna (de
    /// behandlas som fel i en fil, granskningsfix 2).
    pub fn is_fatal(&self) -> bool {
        matches!(
            self,
            Self::Io { .. }
                | Self::Parse { .. }
                | Self::UnsupportedSchema { .. }
                | Self::MissingMeta
                | Self::ForeignJournal { .. }
        )
    }
}

impl IndexError {
    pub(crate) fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

/// Minnesbilden av `_index.jsonl` med uppslagningar och referensräkning.
///
/// Invarianter som upprätthålls: unika nycklar, unik `source_path` och unik `md` bland
/// dokumenten, säkra relativa sökvägar (`md` och asset-`path` under `_assets/`).
/// Referensräkningen räknar **dokument** som refererar ett asset (ett dokument som
/// använder samma bild två gånger räknas en gång). Dokument får referera assets som
/// (ännu) saknas i indexet; avstämningen flaggar dem.
#[derive(Debug, Clone, Default)]
pub struct Index {
    meta: MetaRecord,
    docs: BTreeMap<Id, DocRecord>,
    assets: BTreeMap<Id, AssetRecord>,
    by_source: HashMap<String, Id>,
    by_md: HashMap<String, Id>,
    vector_dedup: HashMap<(String, String), Id>,
    raster_dedup: HashMap<String, Id>,
    refcounts: HashMap<Id, usize>,
}

impl Index {
    /// Ett tomt index med `meta` för den här versionen.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sökvägen till `_index.jsonl` i `dst`.
    pub fn file_path(dst: &Path) -> PathBuf {
        dst.join(INDEX_FILE)
    }

    /// Läser `DST/_index.jsonl`. En saknad eller tom fil ger ett tomt index.
    pub fn load(dst: &Path) -> Result<Self, IndexError> {
        let path = Self::file_path(dst);
        match fs::read_to_string(&path) {
            Ok(text) => Self::from_jsonl(&text, &path),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::new()),
            Err(err) => Err(IndexError::io(path, err)),
        }
    }

    /// Tolkar JSONL-text. `origin` används bara i felmeddelanden.
    ///
    /// Schemat kontrolleras innan posterna tolkas, så att ett framtida schema ger
    /// [`IndexError::UnsupportedSchema`] och inte ett missvisande tolkningsfel.
    pub fn from_jsonl(text: &str, origin: &Path) -> Result<Self, IndexError> {
        let parse_err = |line: usize, message: String| IndexError::Parse {
            path: origin.to_path_buf(),
            line,
            message,
        };
        let mut values = Vec::new();
        for (i, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let value: serde_json::Value =
                serde_json::from_str(line).map_err(|e| parse_err(i + 1, e.to_string()))?;
            values.push((i + 1, value));
        }
        if values.is_empty() {
            return Ok(Self::new());
        }

        let metas: Vec<_> = values
            .iter()
            .filter(|(_, v)| v.get("type").and_then(|t| t.as_str()) == Some("meta"))
            .collect();
        let Some((meta_line, meta)) = metas.first() else {
            return Err(IndexError::MissingMeta);
        };
        if metas.len() > 1 {
            return Err(IndexError::DuplicateKey(META_KEY.to_owned()));
        }
        match meta.get("schema").and_then(|s| s.as_u64()) {
            Some(s) if s == u64::from(SCHEMA_VERSION) => {}
            Some(found) => return Err(IndexError::UnsupportedSchema { found }),
            None => return Err(parse_err(*meta_line, "missing or invalid `schema`".into())),
        }

        let mut index = Self::new();
        for (line, value) in values {
            let record: Record =
                serde_json::from_value(value).map_err(|e| parse_err(line, e.to_string()))?;
            let key = record.key();
            let exists = match &record {
                Record::Meta(_) => false,
                Record::Doc(d) => index.contains_key(&d.key),
                Record::Asset(a) => index.contains_key(&a.key),
            };
            if exists {
                return Err(IndexError::DuplicateKey(key));
            }
            index.apply_record(record, true)?;
        }
        Ok(index)
    }

    /// Serialiserar indexet: en post per rad, `meta` först, sedan `doc` och `asset`,
    /// var för sig sorterade på `key`. Utdata är deterministisk för samma innehåll.
    pub fn to_jsonl(&self) -> String {
        let mut out = String::new();
        let mut push = |r: RecordRef<'_>| {
            // Serialisering av de här typerna kan inte misslyckas (inga icke-strängnycklar).
            if let Ok(line) = serde_json::to_string(&r) {
                out.push_str(&line);
                out.push('\n');
            }
        };
        push(RecordRef::Meta(&self.meta));
        for doc in self.docs.values() {
            push(RecordRef::Doc(doc));
        }
        for asset in self.assets.values() {
            push(RecordRef::Asset(asset));
        }
        out
    }

    /// Skriver indexet atomiskt till `DST/_index.jsonl` (temporärfil + rename) och
    /// sätter `meta.updated_at` och `meta.version` (den här versionen).
    pub fn write_snapshot(&mut self, dst: &Path, updated_at: &str) -> Result<(), IndexError> {
        self.meta.updated_at = updated_at.to_owned();
        self.meta.version = env!("CARGO_PKG_VERSION").to_owned();
        let path = Self::file_path(dst);
        fsio::write_atomic(&path, self.to_jsonl().as_bytes()).map_err(|e| IndexError::io(path, e))
    }

    /// `meta`-posten.
    pub fn meta(&self) -> &MetaRecord {
        &self.meta
    }

    /// Alla dokument, sorterade på id.
    pub fn docs(&self) -> impl Iterator<Item = &DocRecord> {
        self.docs.values()
    }

    /// Alla assets, sorterade på id.
    pub fn assets(&self) -> impl Iterator<Item = &AssetRecord> {
        self.assets.values()
    }

    /// Antal dokument.
    pub fn doc_count(&self) -> usize {
        self.docs.len()
    }

    /// Antal assets.
    pub fn asset_count(&self) -> usize {
        self.assets.len()
    }

    /// Sant om id:t används av ett dokument eller ett asset.
    pub fn contains_key(&self, id: &Id) -> bool {
        self.docs.contains_key(id) || self.assets.contains_key(id)
    }

    /// Dokumentet med id `id`.
    pub fn doc(&self, id: &Id) -> Option<&DocRecord> {
        self.docs.get(id)
    }

    /// Assetet med id `id`.
    pub fn asset(&self, id: &Id) -> Option<&AssetRecord> {
        self.assets.get(id)
    }

    /// Dokumentet för en källsökväg (exakt som på disk).
    pub fn doc_by_source(&self, source_path: &str) -> Option<&DocRecord> {
        self.by_source
            .get(source_path)
            .and_then(|id| self.docs.get(id))
    }

    /// Dokumentet som äger en `.md`-sökväg (relativt `DST`).
    pub fn doc_by_md(&self, md: &str) -> Option<&DocRecord> {
        self.by_md.get(md).and_then(|id| self.docs.get(id))
    }

    /// Deduplicering för vektorbilder: ett lyckat (`status = ok`) vektorasset med samma
    /// `(image_sha256, svg_params)`. Finns flera väljs det med minst id.
    pub fn find_vector_asset(&self, image_sha256: &str, svg_params: &str) -> Option<&AssetRecord> {
        self.vector_dedup
            .get(&(image_sha256.to_owned(), svg_params.to_owned()))
            .and_then(|id| self.assets.get(id))
    }

    /// Deduplicering för rasterbilder: ett rasterasset (`status` `ok` eller
    /// `vector_failed`) med samma `image_sha256`. Finns flera väljs det med minst id.
    pub fn find_raster_asset(&self, image_sha256: &str) -> Option<&AssetRecord> {
        self.raster_dedup
            .get(image_sha256)
            .and_then(|id| self.assets.get(id))
    }

    /// Antal dokument som refererar assetet.
    pub fn refcount(&self, id: &Id) -> usize {
        self.refcounts.get(id).copied().unwrap_or(0)
    }

    /// Assets som inget dokument refererar (tas bara bort med `--prune`), sorterade.
    pub fn unreferenced_assets(&self) -> Vec<Id> {
        self.assets
            .keys()
            .filter(|id| self.refcount(id) == 0)
            .copied()
            .collect()
    }

    /// Lägger till eller ersätter en post (strikt: bryter den mot invarianterna ges fel
    /// och indexet lämnas oförändrat).
    pub fn upsert(&mut self, record: Record) -> Result<(), IndexError> {
        self.apply_record(record, true)
    }

    /// Kontrollerar att `doc` kan läggas in strikt när en annan post som äger samma `md`
    /// tas bort först (som när pipelinen journalför ett dokument). Ändrar ingenting.
    pub fn check_doc(&self, doc: &DocRecord) -> Result<(), IndexError> {
        if !paths::is_safe_relative(&doc.md) {
            return Err(IndexError::UnsafePath {
                key: doc.key.to_string(),
                path: doc.md.clone(),
            });
        }
        if self.assets.contains_key(&doc.key) {
            return Err(IndexError::DuplicateKey(doc.key.to_string()));
        }
        if let Some(existing) = self
            .by_source
            .get(&doc.source_path)
            .copied()
            .filter(|o| *o != doc.key)
        {
            return Err(IndexError::DuplicateSourcePath {
                path: doc.source_path.clone(),
                existing,
            });
        }
        Ok(())
    }

    /// Tar bort posten med nyckel `key` (strikt: okänd nyckel eller asset som fortfarande
    /// refereras ger fel). Returnerar den borttagna posten.
    pub fn remove(&mut self, key: &str) -> Result<Record, IndexError> {
        let id = parse_key(key)?;
        if let Some(refs) = self.refcounts.get(&id).copied().filter(|r| *r > 0)
            && self.assets.contains_key(&id)
        {
            return Err(IndexError::AssetInUse { key: id, refs });
        }
        self.remove_id(&id)
            .ok_or_else(|| IndexError::InvalidKey(key.to_owned()))
    }

    /// Tillämpar en journaloperation strikt (som [`Index::upsert`]/[`Index::remove`]).
    pub fn apply(&mut self, op: &JournalOp) -> Result<(), IndexError> {
        match op {
            JournalOp::Upsert { record } => self.upsert(Record::clone(record)),
            JournalOp::Remove { key } => self.remove(key).map(|_| ()),
        }
    }

    /// Tillämpar en journaloperation vid återuppspelning: idempotent och "senaste vinner".
    ///
    /// Journalen kan spelas upp ovanpå en snapshot som redan innehåller dess ändringar
    /// (avbrott mellan snapshot och trunkering). Därför: borttagning av okänd nyckel
    /// ignoreras, borttagning av refererat asset tillåts, och en upsert som tar en
    /// `source_path`/`md` från ett annat dokument tar bort det dokumentet. Varje sådant
    /// dokument återinförs av en senare operation i samma journal, så sluttillståndet blir
    /// detsamma som efter den ursprungliga körningen.
    pub fn apply_replay(&mut self, op: &JournalOp) -> Result<(), IndexError> {
        match op {
            JournalOp::Upsert { record } => self.apply_record(Record::clone(record), false),
            JournalOp::Remove { key } => {
                self.remove_id(&parse_key(key)?);
                Ok(())
            }
        }
    }

    fn apply_record(&mut self, record: Record, strict: bool) -> Result<(), IndexError> {
        match record {
            Record::Meta(meta) => {
                if meta.key != META_KEY {
                    return Err(IndexError::InvalidKey(meta.key));
                }
                if meta.schema != SCHEMA_VERSION {
                    return Err(IndexError::UnsupportedSchema {
                        found: u64::from(meta.schema),
                    });
                }
                self.meta = meta;
                Ok(())
            }
            Record::Doc(doc) => self.upsert_doc(doc, strict),
            Record::Asset(asset) => self.upsert_asset(asset, strict),
        }
    }

    fn upsert_doc(&mut self, doc: DocRecord, strict: bool) -> Result<(), IndexError> {
        if !paths::is_safe_relative(&doc.md) {
            return Err(IndexError::UnsafePath {
                key: doc.key.to_string(),
                path: doc.md,
            });
        }
        if self.assets.contains_key(&doc.key) {
            if strict {
                return Err(IndexError::DuplicateKey(doc.key.to_string()));
            }
            self.remove_id(&doc.key);
        }
        let src_owner = self
            .by_source
            .get(&doc.source_path)
            .copied()
            .filter(|o| *o != doc.key);
        let md_owner = self.by_md.get(&doc.md).copied().filter(|o| *o != doc.key);
        if strict {
            if let Some(existing) = src_owner {
                return Err(IndexError::DuplicateSourcePath {
                    path: doc.source_path,
                    existing,
                });
            }
            if let Some(existing) = md_owner {
                return Err(IndexError::DuplicateMd {
                    path: doc.md,
                    existing,
                });
            }
        } else {
            for owner in src_owner.into_iter().chain(md_owner) {
                self.remove_doc(&owner);
            }
        }

        self.remove_doc(&doc.key);
        self.by_source.insert(doc.source_path.clone(), doc.key);
        self.by_md.insert(doc.md.clone(), doc.key);
        for asset in doc.assets.iter().collect::<BTreeSet<_>>() {
            *self.refcounts.entry(*asset).or_insert(0) += 1;
        }
        self.docs.insert(doc.key, doc);
        Ok(())
    }

    fn upsert_asset(&mut self, asset: AssetRecord, strict: bool) -> Result<(), IndexError> {
        let expected_prefix = format!("{ASSETS_DIR}/");
        if !paths::is_safe_relative(&asset.path) || !asset.path.starts_with(&expected_prefix) {
            return Err(IndexError::UnsafePath {
                key: asset.key.to_string(),
                path: asset.path,
            });
        }
        if self.docs.contains_key(&asset.key) {
            if strict {
                return Err(IndexError::DuplicateKey(asset.key.to_string()));
            }
            self.remove_doc(&asset.key);
        }
        self.remove_asset(&asset.key);
        let id = asset.key;
        if let Some(key) = vector_key(&asset) {
            let slot = self.vector_dedup.entry(key).or_insert(id);
            *slot = (*slot).min(id);
        }
        if let Some(key) = raster_key(&asset) {
            let slot = self.raster_dedup.entry(key).or_insert(id);
            *slot = (*slot).min(id);
        }
        self.assets.insert(id, asset);
        Ok(())
    }

    /// Tar bort doc eller asset med id:t, utan kontroller.
    fn remove_id(&mut self, id: &Id) -> Option<Record> {
        if let Some(doc) = self.remove_doc(id) {
            return Some(Record::Doc(doc));
        }
        self.remove_asset(id).map(Record::Asset)
    }

    fn remove_doc(&mut self, id: &Id) -> Option<DocRecord> {
        let doc = self.docs.remove(id)?;
        if self.by_source.get(&doc.source_path) == Some(id) {
            self.by_source.remove(&doc.source_path);
        }
        if self.by_md.get(&doc.md) == Some(id) {
            self.by_md.remove(&doc.md);
        }
        for asset in doc.assets.iter().collect::<BTreeSet<_>>() {
            if let Some(count) = self.refcounts.get_mut(asset) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    self.refcounts.remove(asset);
                }
            }
        }
        Some(doc)
    }

    fn remove_asset(&mut self, id: &Id) -> Option<AssetRecord> {
        let asset = self.assets.remove(id)?;
        if let Some(key) = vector_key(&asset)
            && self.vector_dedup.get(&key) == Some(id)
        {
            self.vector_dedup.remove(&key);
            let next = self
                .assets
                .values()
                .find(|a| vector_key(a).as_ref() == Some(&key));
            if let Some(next) = next {
                self.vector_dedup.insert(key, next.key);
            }
        }
        if let Some(key) = raster_key(&asset)
            && self.raster_dedup.get(&key) == Some(id)
        {
            self.raster_dedup.remove(&key);
            let next = self
                .assets
                .values()
                .find(|a| raster_key(a).as_ref() == Some(&key));
            if let Some(next) = next {
                self.raster_dedup.insert(key, next.key);
            }
        }
        Some(asset)
    }
}

fn parse_key(key: &str) -> Result<Id, IndexError> {
    Id::parse(key).map_err(|_| IndexError::InvalidKey(key.to_owned()))
}

fn vector_key(a: &AssetRecord) -> Option<(String, String)> {
    match (&a.mode, &a.status, &a.svg_params) {
        (AssetMode::Vector, AssetStatus::Ok, Some(params)) => {
            Some((a.image_sha256.clone(), params.clone()))
        }
        _ => None,
    }
}

fn raster_key(a: &AssetRecord) -> Option<String> {
    match (&a.mode, &a.status) {
        (AssetMode::Raster, AssetStatus::Ok | AssetStatus::VectorFailed) => {
            Some(a.image_sha256.clone())
        }
        _ => None,
    }
}

/// Resultat av [`IndexStore::open`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenReport {
    /// Antal journaloperationer som spelades upp.
    pub replayed: usize,
    /// Sant om journalens sista rad var avbruten och ignorerades.
    pub torn_tail: bool,
    /// Antal operationer i en främmande journal som kastades (`--discard-journal`).
    pub discarded: usize,
}

/// Val för [`IndexStore::open_with`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OpenOptions {
    /// Kasta en journal som hör till ett annat `DST` i stället för att avbryta
    /// (`--discard-journal`).
    pub discard_foreign_journal: bool,
}

/// Indexet tillsammans med journalen: varje ändring tillämpas på minnesbilden och
/// skrivs sedan till journalen (med `fsync`), och [`IndexStore::checkpoint`] skriver
/// snapshot och tömmer journalen.
///
/// En operation som bryter mot indexets invarianter avvisas innan den journalförs.
/// Misslyckas själva journalskrivningen (I/O-fel) har minnesbilden redan ändrats; då
/// ska körningen avbrytas (nästa start utgår från snapshot + journal).
#[derive(Debug)]
pub struct IndexStore {
    dst: PathBuf,
    index: Index,
    journal: Journal,
}

/// Avgör om en läst journal får spelas upp i `index` (granskningsfix 4). `Ok(true)`:
/// spela upp; `Ok(false)`: främmande journal som ska kastas (`discard`); annars
/// [`IndexError::ForeignJournal`].
pub fn journal_replay_allowed(
    index: &Index,
    read: &JournalRead,
    journal_path: &Path,
    discard: bool,
) -> Result<bool, IndexError> {
    match read.owner(index.meta().dst_id.as_deref()) {
        JournalOwner::Empty | JournalOwner::Same | JournalOwner::Legacy => Ok(true),
        JournalOwner::Foreign { journal } if discard => {
            tracing::warn!(
                path = %journal_path.display(),
                journal_dst_id = journal.as_deref().unwrap_or(""),
                dst_id = index.meta().dst_id.as_deref().unwrap_or(""),
                ops = read.ops.len(),
                "discarding journal that belongs to another target (--discard-journal)"
            );
            Ok(false)
        }
        JournalOwner::Foreign { journal } => Err(IndexError::ForeignJournal {
            path: journal_path.to_path_buf(),
            journal: journal.unwrap_or_else(|| "(none)".to_owned()),
            target: index
                .meta()
                .dst_id
                .clone()
                .unwrap_or_else(|| "(none)".to_owned()),
        }),
    }
}

impl IndexStore {
    /// Läser `DST/_index.jsonl`, spelar upp journalen i `state_dir` ovanpå den och
    /// öppnar journalen för nya operationer (en avbruten sista rad tas bort). En journal
    /// som hör till ett annat `DST` ger [`IndexError::ForeignJournal`].
    pub fn open(dst: &Path, state_dir: &Path) -> Result<(Self, OpenReport), IndexError> {
        Self::open_with(dst, state_dir, OpenOptions::default())
    }

    /// Som [`IndexStore::open`], med val.
    ///
    /// Saknar `DST` ett `dst_id` får det ett nytt, och `_index.jsonl` skrivs direkt (efter
    /// en eventuell uppspelning), innan journalen får ett huvud med id:t. Därmed har ett
    /// `DST` alltid sitt id på disk när en journal pekar på det.
    pub fn open_with(
        dst: &Path,
        state_dir: &Path,
        options: OpenOptions,
    ) -> Result<(Self, OpenReport), IndexError> {
        let mut index = Index::load(dst)?;
        let journal_path = Journal::file_path(state_dir);
        let read = Journal::read(&journal_path)?;
        let mut report = OpenReport {
            torn_tail: read.torn_tail,
            ..OpenReport::default()
        };
        if journal_replay_allowed(
            &index,
            &read,
            &journal_path,
            options.discard_foreign_journal,
        )? {
            report.replayed = journal::replay_read(&read, &mut index)?.applied;
        } else {
            report.discarded = read.ops.len();
        }
        let dst_id = match index.meta.dst_id.clone() {
            Some(id) => id,
            None => {
                // Nytt id: skriv snapshot (med en ev. uppspelad journal utan huvud) innan
                // journalen töms och får ett huvud med id:t.
                let id = Id::generate()
                    .map_err(|e| IndexError::io(dst, io::Error::other(e.to_string())))?
                    .to_string();
                index.meta.dst_id = Some(id.clone());
                fs::create_dir_all(dst).map_err(|e| IndexError::io(dst, e))?;
                index.write_snapshot(dst, &format_timestamp(std::time::SystemTime::now()))?;
                id
            }
        };
        let journal = Journal::open(state_dir, &dst_id)?;
        Ok((
            Self {
                dst: dst.to_path_buf(),
                index,
                journal,
            },
            report,
        ))
    }

    /// Minnesbilden.
    pub fn index(&self) -> &Index {
        &self.index
    }

    /// Målkatalogen.
    pub fn dst(&self) -> &Path {
        &self.dst
    }

    /// Tillämpar en operation och journalför den (en `fsync`).
    pub fn apply(&mut self, op: JournalOp) -> Result<(), IndexError> {
        self.apply_batch(vec![op])
    }

    /// Tillämpar operationerna i ordning och journalför dem med en enda `fsync`. Avvisas
    /// en operation journalförs de som redan tillämpats, och felet returneras.
    pub fn apply_batch(&mut self, ops: Vec<JournalOp>) -> Result<(), IndexError> {
        let mut applied = Vec::with_capacity(ops.len());
        let mut failure = None;
        for op in ops {
            match self.index.apply(&op) {
                Ok(()) => applied.push(op),
                Err(err) => {
                    failure = Some(err);
                    break;
                }
            }
        }
        if !applied.is_empty() {
            self.journal.append_batch(&applied)?;
        }
        failure.map_or(Ok(()), Err)
    }

    /// Kontrollpunkt: skriver `_index.jsonl` atomiskt och tömmer därefter journalen.
    pub fn checkpoint(&mut self, updated_at: &str) -> Result<(), IndexError> {
        self.index.write_snapshot(&self.dst, updated_at)?;
        self.journal.truncate()
    }
}

#[cfg(test)]
mod tests;
