//! Crawlning av källträdet (`/src`, FR-01).
//!
//! Går rekursivt igenom källträdet i bytevis sorterad ordning och returnerar alla filer
//! som ska speglas. Hoppar över:
//!
//! - symlänkar (om inte `follow_symlinks`; då följs de, med skydd mot cykler),
//! - dolda filer och kataloger (namn som börjar med `.`), om inte `include_hidden`,
//! - temporära filer (`temp_file_patterns`, glob mot filnamnet, t.ex. `~$*`),
//! - `exclude`-mönster (glob relativt `SRC`; ett mönster utan `/` matchar också
//!   filnamnet var som helst i trädet, som i `.gitignore`); en matchande katalog
//!   hoppas över med allt under sig,
//! - kataloger som innehåller markörfilen (`.docmirror-ignore`) med allt under sig,
//! - namn som inte är giltig UTF-8 (loggas).
//!
//! Undantagna (`exclude`, markörfil) och överhoppade (dolda, temp, symlänkar) räknas
//! separat i [`CrawlStats`]. [`Filters::is_excluded`] avgör i efterhand om en tidigare
//! publicerad källsökväg nu är undantagen, så att pipelinen kan ta bort dess utdata.
//! Källträdet läses bara, det skrivs aldrig.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use globset::{Glob, GlobBuilder, GlobSet, GlobSetBuilder};
use thiserror::Error;

use crate::config::Config;

/// Fel vid crawlning.
#[derive(Debug, Error)]
pub enum CrawlError {
    /// Ett glob-mönster i konfigurationen är ogiltigt.
    #[error("invalid glob pattern `{pattern}` in {key}: {source}")]
    Pattern {
        /// Mönstret.
        pattern: String,
        /// Konfigurationsnyckeln.
        key: &'static str,
        /// Underliggande fel.
        source: globset::Error,
    },
    /// I/O-fel.
    #[error("cannot read {path}: {source}")]
    Io {
        /// Sökvägen.
        path: PathBuf,
        /// Underliggande fel.
        source: io::Error,
    },
}

/// En fil i källträdet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawlEntry {
    /// Sökväg relativt `SRC` med `/`, exakt som på disk.
    pub source_path: String,
    /// Absolut sökväg.
    pub abs_path: PathBuf,
    /// Storlek i byte.
    pub size: u64,
    /// Ändringstid.
    pub mtime: SystemTime,
}

/// Räknare för sammanfattningen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CrawlStats {
    /// Dolda filer och kataloger som hoppades över.
    pub hidden: usize,
    /// Temporära filer som hoppades över.
    pub temp: usize,
    /// Symlänkar som inte följdes.
    pub symlinks: usize,
    /// Namn som inte är UTF-8, och andra poster som inte kunde läsas.
    pub unreadable: usize,
    /// Filer och kataloger som matchade `exclude`.
    pub excluded: usize,
    /// Kataloger med markörfilen.
    pub ignored_dirs: usize,
}

/// Resultatet av en crawl.
#[derive(Debug, Clone)]
pub struct CrawlResult {
    /// Filerna, sorterade bytevis på `source_path`.
    pub entries: Vec<CrawlEntry>,
    /// Räknare.
    pub stats: CrawlStats,
    /// Filtren, med de kataloger som hade markörfilen.
    pub filters: Filters,
}

/// Filtren (`exclude`, temp-mönster, markörkataloger).
#[derive(Debug, Clone)]
pub struct Filters {
    exclude: GlobSet,
    temp: GlobSet,
    include_hidden: bool,
    follow_symlinks: bool,
    ignore_marker: String,
    ignored_dirs: Vec<String>,
}

fn build_set(patterns: &[String], key: &'static str) -> Result<GlobSet, CrawlError> {
    let mut b = GlobSetBuilder::new();
    for p in patterns {
        let err = |source| CrawlError::Pattern {
            pattern: p.clone(),
            key,
            source,
        };
        // `*` matchar inte `/`; `**` matchar över kataloger.
        let glob: Glob = GlobBuilder::new(p)
            .literal_separator(true)
            .build()
            .map_err(err)?;
        b.add(glob);
        // Ett mönster utan `/` matchar också på godtyckligt djup (som .gitignore).
        if key == "exclude" && !p.contains('/') {
            b.add(
                GlobBuilder::new(&format!("**/{p}"))
                    .literal_separator(true)
                    .build()
                    .map_err(err)?,
            );
        }
    }
    b.build().map_err(|source| CrawlError::Pattern {
        pattern: patterns.join(", "),
        key,
        source,
    })
}

impl Filters {
    /// Filtren ur konfigurationen.
    pub fn from_config(config: &Config) -> Result<Self, CrawlError> {
        Ok(Self {
            exclude: build_set(&config.exclude, "exclude")?,
            temp: build_set(&config.temp_file_patterns, "temp_file_patterns")?,
            include_hidden: config.include_hidden,
            follow_symlinks: config.follow_symlinks,
            ignore_marker: config.ignore_marker.clone(),
            ignored_dirs: Vec::new(),
        })
    }

    /// Sant om sökvägen (relativt `SRC`) matchar `exclude`, eller ligger i (eller under)
    /// en katalog som matchar `exclude` eller har markörfilen.
    pub fn is_excluded(&self, source_path: &str) -> bool {
        // Markörfil i själva SRC-roten undantar allt.
        if self.ignored_dirs.iter().any(String::is_empty) {
            return true;
        }
        let mut prefix_end = 0;
        loop {
            let end = source_path[prefix_end..]
                .find('/')
                .map(|p| prefix_end + p)
                .unwrap_or(source_path.len());
            let prefix = &source_path[..end];
            if self.exclude.is_match(prefix) || self.ignored_dirs.iter().any(|d| d == prefix) {
                return true;
            }
            if end == source_path.len() {
                return false;
            }
            prefix_end = end + 1;
        }
    }

    /// Kataloger (relativt `SRC`) som hade markörfilen vid crawlningen.
    pub fn ignored_dirs(&self) -> &[String] {
        &self.ignored_dirs
    }

    fn is_temp(&self, name: &str) -> bool {
        self.temp.is_match(name)
    }
}

/// Crawlar `root`. Saknad eller oläsbar rot är ett fel; oläsbara poster längre ner
/// loggas och räknas.
pub fn crawl(root: &Path, config: &Config) -> Result<CrawlResult, CrawlError> {
    let mut filters = Filters::from_config(config)?;
    let mut entries = Vec::new();
    let mut stats = CrawlStats::default();
    let mut visited = HashSet::new();
    if let Ok(canon) = fs::canonicalize(root) {
        visited.insert(canon);
    }
    walk_dir(
        root,
        "",
        &mut filters,
        &mut entries,
        &mut stats,
        &mut visited,
        true,
    )?;
    entries.sort_by(|a, b| a.source_path.cmp(&b.source_path));
    Ok(CrawlResult {
        entries,
        stats,
        filters,
    })
}

fn walk_dir(
    dir: &Path,
    rel: &str,
    filters: &mut Filters,
    out: &mut Vec<CrawlEntry>,
    stats: &mut CrawlStats,
    visited: &mut HashSet<PathBuf>,
    is_root: bool,
) -> Result<(), CrawlError> {
    let io_err = |source| CrawlError::Io {
        path: dir.to_path_buf(),
        source,
    };
    let read = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(err) if !is_root => {
            tracing::warn!(path = %dir.display(), error = %err, "cannot read directory; skipping");
            stats.unreadable += 1;
            return Ok(());
        }
        Err(err) => return Err(io_err(err)),
    };
    let mut children = Vec::new();
    for entry in read {
        match entry {
            Ok(e) => children.push(e),
            Err(err) => {
                tracing::warn!(path = %dir.display(), error = %err, "cannot read directory entry");
                stats.unreadable += 1;
            }
        }
    }
    // Markörfilen gäller hela katalogen, oavsett include_hidden.
    let has_marker = children
        .iter()
        .any(|e| e.file_name().to_str() == Some(filters.ignore_marker.as_str()));
    if has_marker {
        tracing::info!(dir = rel, "directory has ignore marker; skipping");
        stats.ignored_dirs += 1;
        filters.ignored_dirs.push(rel.to_owned());
        return Ok(());
    }
    children.sort_by_key(|e| e.file_name());

    for entry in children {
        let os_name = entry.file_name();
        let Some(name) = os_name.to_str() else {
            tracing::warn!(dir = rel, name = ?os_name, "file name is not valid UTF-8; skipping");
            stats.unreadable += 1;
            continue;
        };
        let child_rel = if rel.is_empty() {
            name.to_owned()
        } else {
            format!("{rel}/{name}")
        };
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            stats.unreadable += 1;
            continue;
        };

        // Temporära kontorsfiler räknas som temp även när de är dolda (`.~lock.*#`).
        if !ft.is_dir() && filters.is_temp(name) {
            stats.temp += 1;
            continue;
        }
        if name.starts_with('.') && !filters.include_hidden {
            stats.hidden += 1;
            continue;
        }

        let meta = if ft.is_symlink() {
            if !filters.follow_symlinks {
                tracing::debug!(path = child_rel, "symlink not followed");
                stats.symlinks += 1;
                continue;
            }
            match fs::metadata(&path) {
                Ok(m) => m,
                Err(err) => {
                    tracing::warn!(path = child_rel, error = %err, "broken symlink; skipping");
                    stats.unreadable += 1;
                    continue;
                }
            }
        } else {
            match entry.metadata() {
                Ok(m) => m,
                Err(err) => {
                    tracing::warn!(path = child_rel, error = %err, "cannot stat; skipping");
                    stats.unreadable += 1;
                    continue;
                }
            }
        };

        if filters.exclude.is_match(&child_rel) {
            tracing::debug!(path = child_rel, "excluded by pattern");
            stats.excluded += 1;
            continue;
        }

        if meta.is_dir() {
            if ft.is_symlink() {
                // Skydd mot cykler när symlänkar följs.
                let fresh = fs::canonicalize(&path).is_ok_and(|c| visited.insert(c));
                if !fresh {
                    tracing::warn!(path = child_rel, "symlink cycle; skipping");
                    stats.symlinks += 1;
                    continue;
                }
            }
            walk_dir(&path, &child_rel, filters, out, stats, visited, false)?;
        } else if meta.is_file() {
            out.push(CrawlEntry {
                source_path: child_rel,
                abs_path: path,
                size: meta.len(),
                mtime: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            });
        } else {
            // Uttag, FIFO, enheter: inte filer att spegla.
            stats.unreadable += 1;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(root: &Path, rel: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, rel.as_bytes()).unwrap();
    }

    fn paths(r: &CrawlResult) -> Vec<&str> {
        r.entries.iter().map(|e| e.source_path.as_str()).collect()
    }

    #[test]
    fn fr01_hidden_temp_ignored_and_excluded() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for f in [
            "a.pdf",
            ".dold.txt",
            ".dolda/x.txt",
            "m/~$lås.docx",
            "m/.~lock.x.odt#",
            "m/x.tmp",
            "m/ok.docx",
            "känsligt/.docmirror-ignore",
            "känsligt/löner.txt",
            "känsligt/under/djup.txt",
            "logg/app.log",
            "n/deep/app.log",
            "hemligt/a.txt",
            "z.txt",
        ] {
            touch(root, f);
        }
        let config = Config {
            exclude: vec!["*.log".into(), "hemligt".into()],
            ..Config::default()
        };
        let r = crawl(root, &config).unwrap();
        assert_eq!(paths(&r), ["a.pdf", "m/ok.docx", "z.txt"]);
        assert_eq!(r.stats.hidden, 2);
        assert_eq!(r.stats.temp, 3);
        assert_eq!(r.stats.ignored_dirs, 1);
        assert_eq!(r.stats.excluded, 3);
        assert!(r.filters.is_excluded("känsligt/löner.txt"));
        assert!(r.filters.is_excluded("känsligt/under/djup.txt"));
        assert!(r.filters.is_excluded("hemligt/a.txt"));
        assert!(r.filters.is_excluded("x/y/z.log"));
        assert!(!r.filters.is_excluded("a.pdf"));
        assert!(!r.filters.is_excluded("känsligt2/a.txt"));

        let with_hidden = Config {
            include_hidden: true,
            ..config
        };
        let r = crawl(root, &with_hidden).unwrap();
        assert_eq!(
            paths(&r),
            [".dold.txt", ".dolda/x.txt", "a.pdf", "m/ok.docx", "z.txt"]
        );
        assert_eq!(r.entries[2].size, 5);
    }

    #[cfg(unix)]
    #[test]
    fn fr01_symlinks_are_not_followed_by_default() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("src");
        touch(&root, "real/a.txt");
        touch(dir.path(), "outside/secret.txt");
        std::os::unix::fs::symlink(dir.path().join("outside"), root.join("link-dir")).unwrap();
        std::os::unix::fs::symlink(root.join("real/a.txt"), root.join("link.txt")).unwrap();
        std::os::unix::fs::symlink(&root, root.join("real/loop")).unwrap();

        let r = crawl(&root, &Config::default()).unwrap();
        assert_eq!(paths(&r), ["real/a.txt"]);
        assert_eq!(r.stats.symlinks, 3);

        let follow = Config {
            follow_symlinks: true,
            ..Config::default()
        };
        let r = crawl(&root, &follow).unwrap();
        assert_eq!(paths(&r), ["link-dir/secret.txt", "link.txt", "real/a.txt"]);
    }

    #[test]
    fn fr01_corpus_file_list() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corpus");
        let r = crawl(&root, &Config::default()).unwrap();
        let p = paths(&r);
        assert!(p.contains(&"avtal/Avtal 2024 – leverantör.pdf"));
        assert!(!p.iter().any(|s| s.starts_with(".dold")));
        assert!(!p.iter().any(|s| s.contains("~$")));
        assert!(!p.iter().any(|s| s.starts_with("känsligt/")));
        assert_eq!(r.stats.ignored_dirs, 1);
    }
}
