//! Kontroll av `DST`-invarianterna (`docs/kontrakt/utdata.md`, NFR-03). Används av testerna
//! och av release-kontrollen.
//!
//! [`check`] går igenom `DST` utan att följa symlänkar och kontrollerar:
//!
//! - att `DST` bara innehåller `_index.jsonl` i roten, filer
//!   `_assets/<två första tecknen>/<id>.<ext>` (känd bildändelse), `.md`-filer utanför
//!   `_assets/` och kataloger; inga temporärfiler, symlänkar eller andra filer;
//! - att `_index.jsonl` går att läsa (om den finns), att varje `doc`-post pekar på en
//!   befintlig `.md`, att varje `.md` har en `doc`-post, och att varje asset-post har
//!   sin fil;
//! - att varje asset-id som en `doc`-post eller en `.md` (bildlänk eller
//!   bildtextblock) refererar finns både som fil och som `asset`-post.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use crate::fsio;
use crate::index::{Id, Index};
use crate::paths::{ASSETS_DIR, INDEX_FILE, MD_EXTENSION};

/// Tillåtna ändelser under `_assets/`.
pub const ASSET_EXTENSIONS: &[&str] = &["svg", "png", "jpg", "gif", "webp", "tiff", "bmp"];

/// Kontrollerar invarianterna. `Err` innehåller en rad per brott.
pub fn check(dst: &Path) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    let mut md_files: Vec<String> = Vec::new();
    let mut asset_files: HashSet<String> = HashSet::new();

    let mut entries = Vec::new();
    if let Err(e) = fsio::walk(dst, &mut |p, is_dir| {
        entries.push((p.to_path_buf(), is_dir))
    }) {
        return Err(vec![format!("cannot walk {}: {e}", dst.display())]);
    }
    for (abs, is_dir) in entries {
        let rel = abs
            .strip_prefix(dst)
            .unwrap_or(&abs)
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let is_symlink = abs
            .symlink_metadata()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        if is_symlink {
            errors.push(format!("symlink in DST: {rel}"));
            continue;
        }
        if fsio::is_temp_name(&abs) {
            errors.push(format!("leftover temporary file: {rel}"));
            continue;
        }
        if is_dir {
            if rel == INDEX_FILE {
                errors.push(format!("{INDEX_FILE} is a directory"));
            }
            if let Some(rest) = rel.strip_prefix(&format!("{ASSETS_DIR}/"))
                && (rest.contains('/') || rest.chars().count() != 2)
            {
                errors.push(format!("unexpected directory under {ASSETS_DIR}/: {rel}"));
            }
            continue;
        }
        if rel == INDEX_FILE {
            continue;
        }
        if rel == ASSETS_DIR {
            errors.push(format!("{ASSETS_DIR} is a file"));
        } else if let Some(rest) = rel.strip_prefix(&format!("{ASSETS_DIR}/")) {
            if valid_asset_name(rest) {
                asset_files.insert(rel);
            } else {
                errors.push(format!("unexpected file under {ASSETS_DIR}/: {rel}"));
            }
        } else if rel.ends_with(MD_EXTENSION) {
            md_files.push(rel);
        } else {
            errors.push(format!("file outside the output contract: {rel}"));
        }
    }

    let index = match Index::load(dst) {
        Ok(i) => i,
        Err(e) => {
            errors.push(format!("cannot read {INDEX_FILE}: {e}"));
            return Err(errors);
        }
    };
    let indexed_assets: HashSet<&str> = index.assets().map(|a| a.path.as_str()).collect();
    for a in index.assets() {
        if !asset_files.contains(&a.path) {
            errors.push(format!("asset record {} has no file {}", a.key, a.path));
        } else if a.path.ends_with(".svg") {
            // Invariant 14: SVG:n bär sitt asset-id i <metadata> och är giltig.
            match fs::read_to_string(dst.join(&a.path)) {
                Ok(svg) => {
                    if !svg.contains(&format!("\"asset\":\"{}\"", a.key)) {
                        errors.push(format!("SVG {} lacks <metadata> with its asset id", a.path));
                    }
                    if let Err(e) = crate::svg_validate::validate(&svg, u64::MAX) {
                        errors.push(format!("SVG {} is invalid: {e}", a.path));
                    }
                }
                Err(e) => errors.push(format!("cannot read {}: {e}", a.path)),
            }
        }
    }
    for f in &asset_files {
        if !indexed_assets.contains(f.as_str()) {
            errors.push(format!("asset file without record: {f}"));
        }
    }
    let md_set: HashSet<&str> = md_files.iter().map(String::as_str).collect();
    for d in index.docs() {
        if !md_set.contains(d.md.as_str()) {
            errors.push(format!("doc record {} points to missing {}", d.key, d.md));
        }
        for a in &d.assets {
            if index.asset(a).is_none() {
                errors.push(format!("doc {} references unknown asset {a}", d.key));
            }
        }
    }
    for md in &md_files {
        if index.doc_by_md(md).is_none() {
            errors.push(format!(".md without doc record: {md}"));
        }
        match fs::read_to_string(dst.join(md)) {
            Ok(text) => {
                for id in referenced_assets(&text) {
                    if index.asset(&id).is_none() {
                        errors.push(format!("{md} references asset {id} without record"));
                    }
                }
            }
            Err(e) => errors.push(format!("cannot read {md}: {e}")),
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn valid_asset_name(rest: &str) -> bool {
    let Some((shard, file)) = rest.split_once('/') else {
        return false;
    };
    let Some((id, ext)) = file.split_once('.') else {
        return false;
    };
    Id::parse(id).is_ok() && id.starts_with(shard) && ASSET_EXTENSIONS.contains(&ext)
}

/// Asset-id:n som en `.md` refererar: bildlänkar till `_assets/` och bildtextblock.
pub fn referenced_assets(md: &str) -> Vec<Id> {
    let mut out = Vec::new();
    for line in md.lines() {
        if let Some(rest) = line.strip_prefix("<!-- docmirror:image-text ") {
            if let Some(id) = rest
                .split_whitespace()
                .next()
                .and_then(|s| Id::parse(s).ok())
            {
                out.push(id);
            }
            continue;
        }
        let mut search = line;
        while let Some(pos) = search.find("_assets/") {
            let after = &search[pos + "_assets/".len()..];
            if let Some(file) = after.split('/').nth(1) {
                let stem = file.split(['.', ')']).next().unwrap_or("");
                if let Ok(id) = Id::parse(stem) {
                    out.push(id);
                }
            }
            search = after;
        }
    }
    out
}
