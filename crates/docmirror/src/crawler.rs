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
//! **Jämförelser (granskningsfix 7, 2026-12-11):** `exclude`, temp-mönster och markörfilens
//! namn jämförs mot sökvägens NFC-form (macOS/SMB levererar ofta NFD) och, med
//! `exclude_case_insensitive = true` (standard), skiftlägesokänsligt ([`paths::fold_key`]
//! på både mönster och sökväg). Ett undantag ska aldrig missas för att källan stavar
//! namnet annorlunda än konfigurationen.
//!
//! **Oläsbara poster (granskningsfix 8, 2026-12-11):** kataloger som inte går att läsa
//! och poster som inte går att undersöka (stat, filtyp, trasig symlänk som följs)
//! sparas i [`CrawlResult::unreadable`]. Pipelinen skyddar då deras utdata i `DST` från
//! `--prune` och från hanteringen av försvunna källor i den körningen, och listar dem som
//! varningar i sammanfattningen.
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
use crate::paths;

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
    /// Sökvägar (relativt `SRC`, `""` = roten) till kataloger som inte kunde läsas helt
    /// och poster som inte kunde undersökas, sorterade. Allt på eller under dem är skyddat
    /// ([`CrawlResult::is_protected`]).
    pub unreadable: Vec<String>,
}

impl CrawlResult {
    /// Sant om källsökvägen är, eller ligger under, en post som inte kunde läsas. Dess
    /// utdata får då inte tas bort som försvunnen i den här körningen.
    pub fn is_protected(&self, source_path: &str) -> bool {
        self.unreadable.iter().any(|u| {
            u.is_empty()
                || source_path == u
                || source_path
                    .strip_prefix(u.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        })
    }
}

/// Filtren (`exclude`, temp-mönster, markörkataloger).
#[derive(Debug, Clone)]
pub struct Filters {
    exclude: GlobSet,
    temp: GlobSet,
    case_insensitive: bool,
    include_hidden: bool,
    follow_symlinks: bool,
    ignore_marker: String,
    /// Vikta nycklar ([`Filters::key`]) för kataloger med markörfilen.
    ignored_dirs: Vec<String>,
}

fn build_set(
    patterns: &[String],
    key: &'static str,
    case_insensitive: bool,
) -> Result<GlobSet, CrawlError> {
    let mut b = GlobSetBuilder::new();
    for p in patterns {
        let err = |source| CrawlError::Pattern {
            pattern: p.clone(),
            key,
            source,
        };
        // Mönstret viks som sökvägarna (NFC, ev. gemener).
        let folded = paths::fold_key(p, case_insensitive);
        // `*` matchar inte `/`; `**` matchar över kataloger.
        let glob: Glob = GlobBuilder::new(&folded)
            .literal_separator(true)
            .build()
            .map_err(err)?;
        b.add(glob);
        // Ett mönster utan `/` matchar också på godtyckligt djup (som .gitignore).
        if key == "exclude" && !folded.contains('/') {
            b.add(
                GlobBuilder::new(&format!("**/{folded}"))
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
        let ci = config.exclude_case_insensitive;
        Ok(Self {
            exclude: build_set(&config.exclude, "exclude", ci)?,
            temp: build_set(&config.temp_file_patterns, "temp_file_patterns", ci)?,
            case_insensitive: ci,
            include_hidden: config.include_hidden,
            follow_symlinks: config.follow_symlinks,
            ignore_marker: config.ignore_marker.clone(),
            ignored_dirs: Vec::new(),
        })
    }

    /// Jämförelsenyckeln för en sökväg: NFC och, med `exclude_case_insensitive`, gemener.
    fn key(&self, path: &str) -> String {
        paths::fold_key(path, self.case_insensitive)
    }

    /// Sant om sökvägen (relativt `SRC`) matchar `exclude`, eller ligger i (eller under)
    /// en katalog som matchar `exclude` eller har markörfilen.
    pub fn is_excluded(&self, source_path: &str) -> bool {
        // Markörfil i själva SRC-roten undantar allt.
        if self.ignored_dirs.iter().any(String::is_empty) {
            return true;
        }
        let path = self.key(source_path);
        let mut prefix_end = 0;
        loop {
            let end = path[prefix_end..]
                .find('/')
                .map(|p| prefix_end + p)
                .unwrap_or(path.len());
            let prefix = &path[..end];
            if self.exclude.is_match(prefix) || self.ignored_dirs.iter().any(|d| d == prefix) {
                return true;
            }
            if end == path.len() {
                return false;
            }
            prefix_end = end + 1;
        }
    }

    /// Sant om `name` är markörfilens namn (NFC, ev. skiftlägesokänsligt).
    pub fn is_marker(&self, name: &str) -> bool {
        self.key(name) == self.key(&self.ignore_marker)
    }

    /// Sant om katalogen `dir` innehåller markörfilen (används för `SRC`-roten innan
    /// crawlningen). Fel vid läsning ger `false`.
    pub fn dir_has_marker(&self, dir: &Path) -> bool {
        fs::read_dir(dir).is_ok_and(|rd| {
            rd.flatten()
                .any(|e| e.file_name().to_str().is_some_and(|n| self.is_marker(n)))
        })
    }

    /// Kataloger (vikta nycklar relativt `SRC`) som hade markörfilen vid crawlningen.
    pub fn ignored_dirs(&self) -> &[String] {
        &self.ignored_dirs
    }

    /// Sant om crawlningen aldrig går ner i katalogen `rel` med namnet `name` (dold utan
    /// `include_hidden`, eller `exclude`). Används av inotify-källan i `watch`, så att
    /// sådana kataloger inte får någon watch.
    pub fn skips_dir(&self, name: &str, rel: &str) -> bool {
        (name.starts_with('.') && !self.include_hidden) || self.is_excluded_path(rel)
    }

    /// Sant om en ändring av posten `rel` (relativt `SRC`, sista ledet `name`) inte kan
    /// påverka resultatet: temporär fil, dold post eller undantagen sökväg. Markörfilen
    /// räknas alltid (den ändrar vad som undantas).
    pub fn ignores_change(&self, name: &str, rel: &str, is_dir: bool) -> bool {
        if self.is_marker(name) {
            return false;
        }
        (!is_dir && self.is_temp(name))
            || (name.starts_with('.') && !self.include_hidden)
            || self.is_excluded_path(rel)
    }

    /// Om symlänkar följs.
    pub fn follows_symlinks(&self) -> bool {
        self.follow_symlinks
    }

    fn is_temp(&self, name: &str) -> bool {
        self.temp.is_match(self.key(name))
    }

    fn is_excluded_path(&self, rel: &str) -> bool {
        self.exclude.is_match(self.key(rel))
    }
}

/// Crawlar `root`. Saknad eller oläsbar rot är ett fel; oläsbara poster längre ner
/// loggas, räknas och skyddas ([`CrawlResult::unreadable`]).
pub fn crawl(root: &Path, config: &Config) -> Result<CrawlResult, CrawlError> {
    let mut filters = Filters::from_config(config)?;
    let mut walk = Walk {
        entries: Vec::new(),
        stats: CrawlStats::default(),
        visited: HashSet::new(),
        unreadable: Vec::new(),
    };
    if let Ok(canon) = fs::canonicalize(root) {
        walk.visited.insert(canon);
    }
    walk_dir(root, "", &mut filters, &mut walk, true)?;
    walk.entries
        .sort_by(|a, b| a.source_path.cmp(&b.source_path));
    walk.unreadable.sort();
    walk.unreadable.dedup();
    Ok(CrawlResult {
        entries: walk.entries,
        stats: walk.stats,
        filters,
        unreadable: walk.unreadable,
    })
}

/// Tillstånd under crawlningen.
struct Walk {
    entries: Vec<CrawlEntry>,
    stats: CrawlStats,
    visited: HashSet<PathBuf>,
    unreadable: Vec<String>,
}

impl Walk {
    fn unreadable(&mut self, rel: &str) {
        self.stats.unreadable += 1;
        self.unreadable.push(rel.to_owned());
    }
}

fn walk_dir(
    dir: &Path,
    rel: &str,
    filters: &mut Filters,
    w: &mut Walk,
    is_root: bool,
) -> Result<(), CrawlError> {
    let io_err = |source| CrawlError::Io {
        path: dir.to_path_buf(),
        source,
    };
    let read = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(err) if !is_root => {
            tracing::warn!(path = %dir.display(), error = %err, "cannot read directory; skipping (its output in DST is kept)");
            w.unreadable(rel);
            return Ok(());
        }
        Err(err) => return Err(io_err(err)),
    };
    let mut children = Vec::new();
    for entry in read {
        match entry {
            Ok(e) => children.push(e),
            Err(err) => {
                // Katalogen kunde inte läsas helt: allt under den skyddas.
                tracing::warn!(path = %dir.display(), error = %err, "cannot read directory entry; directory output in DST is kept");
                w.unreadable(rel);
            }
        }
    }
    // Markörfilen gäller hela katalogen, oavsett include_hidden.
    let has_marker = children
        .iter()
        .any(|e| e.file_name().to_str().is_some_and(|n| filters.is_marker(n)));
    if has_marker {
        tracing::info!(dir = rel, "directory has ignore marker; skipping");
        w.stats.ignored_dirs += 1;
        let key = filters.key(rel);
        filters.ignored_dirs.push(key);
        return Ok(());
    }
    children.sort_by_key(|e| e.file_name());

    for entry in children {
        let os_name = entry.file_name();
        let Some(name) = os_name.to_str() else {
            tracing::warn!(dir = rel, name = ?os_name, "file name is not valid UTF-8; skipping");
            w.stats.unreadable += 1;
            continue;
        };
        let child_rel = if rel.is_empty() {
            name.to_owned()
        } else {
            format!("{rel}/{name}")
        };
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            tracing::warn!(
                path = child_rel,
                "cannot determine file type; skipping (its output in DST is kept)"
            );
            w.unreadable(&child_rel);
            continue;
        };

        // Temporära kontorsfiler räknas som temp även när de är dolda (`.~lock.*#`).
        if !ft.is_dir() && filters.is_temp(name) {
            w.stats.temp += 1;
            continue;
        }
        if name.starts_with('.') && !filters.include_hidden {
            w.stats.hidden += 1;
            continue;
        }

        let meta = if ft.is_symlink() {
            if !filters.follow_symlinks {
                tracing::debug!(path = child_rel, "symlink not followed");
                w.stats.symlinks += 1;
                continue;
            }
            match fs::metadata(&path) {
                Ok(m) => m,
                Err(err) => {
                    tracing::warn!(path = child_rel, error = %err, "broken symlink; skipping (its output in DST is kept)");
                    w.unreadable(&child_rel);
                    continue;
                }
            }
        } else {
            match entry.metadata() {
                Ok(m) => m,
                Err(err) => {
                    tracing::warn!(path = child_rel, error = %err, "cannot stat; skipping (its output in DST is kept)");
                    w.unreadable(&child_rel);
                    continue;
                }
            }
        };

        if filters.is_excluded_path(&child_rel) {
            tracing::debug!(path = child_rel, "excluded by pattern");
            w.stats.excluded += 1;
            continue;
        }

        if meta.is_dir() {
            if ft.is_symlink() {
                // Skydd mot cykler när symlänkar följs.
                let fresh = fs::canonicalize(&path).is_ok_and(|c| w.visited.insert(c));
                if !fresh {
                    tracing::warn!(path = child_rel, "symlink cycle; skipping");
                    w.stats.symlinks += 1;
                    continue;
                }
            }
            walk_dir(&path, &child_rel, filters, w, false)?;
        } else if meta.is_file() {
            w.entries.push(CrawlEntry {
                source_path: child_rel,
                abs_path: path,
                size: meta.len(),
                mtime: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            });
        } else {
            // Uttag, FIFO, enheter: inte filer att spegla.
            w.stats.unreadable += 1;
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

    /// Granskningsfix 7: `exclude`, temp-mönster och markörfilen jämförs mot NFC-formen
    /// och (standard) skiftlägesokänsligt.
    #[test]
    fn review_07_exclude_matches_nfc_and_case_insensitively() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        // NFD på disk (som från macOS/SMB), NFC i konfigurationen.
        let nfd = "Lo\u{308}ner";
        touch(root, &format!("{nfd}/a.txt"));
        touch(root, "Hemligt/b.PDF");
        touch(root, "rapport.TMP");
        touch(root, "Skyddat/.DOCMIRROR-IGNORE");
        touch(root, "Skyddat/c.txt");
        touch(root, "ok.txt");
        let config = Config {
            exclude: vec!["L\u{f6}ner".into(), "hemligt/*.pdf".into()],
            ..Config::default()
        };
        let r = crawl(root, &config).unwrap();
        assert_eq!(paths(&r), ["ok.txt"]);
        assert_eq!(r.stats.temp, 1);
        assert_eq!(r.stats.ignored_dirs, 1);
        assert!(r.filters.is_excluded(&format!("{nfd}/a.txt")));
        assert!(r.filters.is_excluded("HEMLIGT/b.pdf"));
        assert!(r.filters.is_excluded("skyddat/c.txt"));
        assert!(!r.filters.is_excluded("ok.txt"));

        // Skiftlägeskänsligt när det är avstängt (NFC gäller fortfarande).
        let strict = Config {
            exclude_case_insensitive: false,
            ..config
        };
        let r = crawl(root, &strict).unwrap();
        assert_eq!(
            paths(&r),
            ["Hemligt/b.PDF", "Skyddat/c.txt", "ok.txt", "rapport.TMP"]
        );
        assert!(r.filters.is_excluded(&format!("{nfd}/a.txt")));
    }

    /// Granskningsfix 8: poster som inte kan läsas sparas, så att deras utdata skyddas.
    #[cfg(unix)]
    #[test]
    fn review_08_unreadable_entries_are_recorded_and_protected() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        touch(root, "ok/a.txt");
        touch(root, "las/b.txt");
        // En trasig symlänk som följs går inte att undersöka (även som root).
        std::os::unix::fs::symlink(root.join("saknas"), root.join("ok/trasig.txt")).unwrap();
        let config = Config {
            follow_symlinks: true,
            ..Config::default()
        };
        let r = crawl(root, &config).unwrap();
        assert_eq!(r.unreadable, ["ok/trasig.txt"]);
        assert!(r.is_protected("ok/trasig.txt"));
        assert!(!r.is_protected("ok/trasig.txt2"));
        assert!(!r.is_protected("ok/a.txt"));

        // En katalog utan läsrätt (gäller inte root, som läser ändå).
        use std::os::unix::fs::PermissionsExt;
        let locked = root.join("las");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let unreadable_for_us = fs::read_dir(&locked).is_err();
        let r = crawl(root, &config).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        if unreadable_for_us {
            assert!(r.unreadable.contains(&"las".to_owned()));
            assert!(r.is_protected("las/b.txt"));
        }
    }
}
