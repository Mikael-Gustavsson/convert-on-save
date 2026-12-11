//! Avstämning av indexet mot `DST` vid start (FR-14), uppdelad i [`plan`] (läser bara)
//! och [`apply`] (tar bort), så att den går att testa och visa vid `--dry-run`.
//!
//! [`apply`] tar bara bort sådant som aldrig är publicerat: temporärfiler och filer
//! under `_assets/` som saknar `asset`-post (från en avbruten körning). Övriga fynd
//! rapporteras till anroparen:
//! - dokument som ska konverteras om (`.md` saknas, har ändrats, eller refererar ett
//!   asset som saknas som post eller fil),
//! - `.md`-filer som ingen `doc`-post pekar på (tas bort av anroparen bara vid `--prune`
//!   eller när källan är undantagen),
//! - assets utan referenser (tas bort bara vid `--prune`),
//! - asset-poster vars fil saknas, och främmande filer som inte hör hemma i `DST`.
//!
//! Avstämningen ska köras **efter** att journalen spelats upp, så att assets som bara
//! finns i journalen räknas som kända.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::{Id, Index, IndexError};
use crate::fsio;
use crate::paths::{ASSETS_DIR, INDEX_FILE, MD_EXTENSION};

/// Varför ett dokument ska konverteras om.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReconvertReason {
    /// `.md`-filen saknas.
    MdMissing,
    /// `.md`-filens SHA-256 stämmer inte med `md_sha256`.
    MdMismatch,
    /// Dokumentet refererar ett asset som saknas som post eller som fil.
    AssetMissing(Id),
}

/// Vad avstämningen hittade. Alla sökvägar är relativa `DST`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReconcilePlan {
    /// Kvarlämnade temporärfiler (`.docmirror-tmp-*`), tas bort av [`apply`].
    pub temp_files: Vec<PathBuf>,
    /// Filer under `_assets/` som ingen `asset`-post pekar på, tas bort av [`apply`].
    pub orphan_asset_files: Vec<PathBuf>,
    /// Asset-poster vars fil saknas.
    pub missing_asset_files: Vec<Id>,
    /// Dokument som ska konverteras om, med (första) orsak, sorterade på id.
    pub reconvert: Vec<(Id, ReconvertReason)>,
    /// `.md`-filer som ingen `doc`-post pekar på.
    pub stray_md: Vec<PathBuf>,
    /// Asset-poster som inget dokument refererar (tas bara bort med `--prune`).
    pub unreferenced_assets: Vec<Id>,
    /// Övriga filer utanför kontraktet (inte `.md`, inte under `_assets/`, inte
    /// `_index.jsonl`). Rapporteras, tas inte bort.
    pub foreign_files: Vec<PathBuf>,
}

impl ReconcilePlan {
    /// Sant om inget behöver göras eller rapporteras.
    pub fn is_clean(&self) -> bool {
        *self == Self::default()
    }
}

/// Vad [`apply`] tog bort.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    /// Antal borttagna temporärfiler.
    pub removed_temp_files: usize,
    /// Antal borttagna föräldralösa asset-filer.
    pub removed_asset_files: usize,
    /// Antal borttagna tomma kataloger under `_assets/`.
    pub removed_dirs: usize,
}

/// Går igenom `dst` (utan att följa symlänkar) och jämför med `index`. Ändrar ingenting.
/// En saknad `dst` ger en plan där alla dokument saknar `.md`.
pub fn plan(dst: &Path, index: &Index) -> Result<ReconcilePlan, IndexError> {
    let mut plan = ReconcilePlan::default();
    let known_assets: HashSet<&str> = index.assets().map(|a| a.path.as_str()).collect();

    if dst.symlink_metadata().is_ok() {
        let mut files: Vec<PathBuf> = Vec::new();
        fsio::walk(dst, &mut |path, is_dir| {
            if !is_dir {
                files.push(path.to_path_buf());
            }
        })
        .map_err(|e| IndexError::io(dst, e))?;

        for abs in files {
            let rel = abs.strip_prefix(dst).unwrap_or(&abs).to_path_buf();
            let rel_str = rel_to_slash(&rel);
            if fsio::is_temp_name(&rel) {
                plan.temp_files.push(rel);
            } else if rel_str.starts_with(&format!("{ASSETS_DIR}/")) {
                if !known_assets.contains(rel_str.as_str()) {
                    plan.orphan_asset_files.push(rel);
                }
            } else if rel_str == INDEX_FILE {
                // Själva indexet.
            } else if rel_str.ends_with(MD_EXTENSION) {
                if index.doc_by_md(&rel_str).is_none() {
                    plan.stray_md.push(rel);
                }
            } else {
                plan.foreign_files.push(rel);
            }
        }
    }

    let mut missing_files: HashSet<Id> = HashSet::new();
    for asset in index.assets() {
        if dst.join(&asset.path).symlink_metadata().is_err() {
            missing_files.insert(asset.key);
            plan.missing_asset_files.push(asset.key);
        }
    }

    let mut reconvert: BTreeMap<Id, ReconvertReason> = BTreeMap::new();
    for doc in index.docs() {
        let md_path = dst.join(&doc.md);
        let reason = match fsio::sha256_file(&md_path) {
            // En katalog (eller fil i vägen för en katalog) där .md ska ligga: .md saknas;
            // skrivningen blir sedan ett fel för just den filen (granskningsfix 1).
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::NotFound
                        | io::ErrorKind::IsADirectory
                        | io::ErrorKind::NotADirectory
                ) =>
            {
                Some(ReconvertReason::MdMissing)
            }
            Err(err) => return Err(IndexError::io(md_path, err)),
            Ok(hash) if hash != doc.md_sha256 => Some(ReconvertReason::MdMismatch),
            Ok(_) => doc
                .assets
                .iter()
                .find(|a| index.asset(a).is_none() || missing_files.contains(a))
                .map(|a| ReconvertReason::AssetMissing(*a)),
        };
        if let Some(reason) = reason {
            reconvert.insert(doc.key, reason);
        }
    }
    plan.reconvert = reconvert.into_iter().collect();
    plan.unreferenced_assets = index.unreferenced_assets();
    Ok(plan)
}

/// Tar bort temporärfiler och föräldralösa asset-filer enligt `plan`, och därefter tomma
/// kataloger under `_assets/` (men inte `_assets/` självt). Filer som redan försvunnit
/// ignoreras.
pub fn apply(dst: &Path, plan: &ReconcilePlan) -> Result<ReconcileReport, IndexError> {
    let mut report = ReconcileReport::default();
    for rel in &plan.temp_files {
        if remove_file_if_exists(&dst.join(rel))? {
            report.removed_temp_files += 1;
        }
    }
    for rel in &plan.orphan_asset_files {
        if remove_file_if_exists(&dst.join(rel))? {
            report.removed_asset_files += 1;
        }
    }
    let assets = dst.join(ASSETS_DIR);
    if assets.is_dir() {
        let mut dirs = Vec::new();
        fsio::walk(&assets, &mut |path, is_dir| {
            if is_dir {
                dirs.push(path.to_path_buf());
            }
        })
        .map_err(|e| IndexError::io(&assets, e))?;
        // Djupast först, så att nästlade tomma kataloger försvinner.
        dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
        for dir in dirs {
            let empty = fs::read_dir(&dir)
                .map_err(|e| IndexError::io(&dir, e))?
                .next()
                .is_none();
            if empty {
                fs::remove_dir(&dir).map_err(|e| IndexError::io(&dir, e))?;
                report.removed_dirs += 1;
            }
        }
    }
    Ok(report)
}

fn remove_file_if_exists(path: &Path) -> Result<bool, IndexError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(IndexError::io(path, err)),
    }
}

/// Relativ sökväg med `/` som avgränsare (förlustfri för UTF-8-namn).
fn rel_to_slash(rel: &Path) -> String {
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}
