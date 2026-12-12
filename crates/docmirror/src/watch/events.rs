//! Filhändelser med inotify (WP11.3). Händelserna är bara en **signal** att starta
//! nästa pass tidigare; korrektheten kommer alltid från det inkrementella passet
//! (utredningen, avsnitt 3.5, alternativ A).
//!
//! - En watch per katalog (inotify är inte rekursivt). Dolda (utan `include_hidden`) och
//!   undantagna kataloger får ingen watch; symlänkar följs bara med `follow_symlinks`.
//! - Nya kataloger (`IN_CREATE`/`IN_MOVED_TO` med `IN_ISDIR`) får watches direkt, med
//!   allt under sig (det som hann skapas innan fångas av passet).
//! - Ändringar av temporära, dolda och undantagna filer ignoreras ([`Filters::ignores_change`]).
//! - `IN_Q_OVERFLOW`: händelser har tappats. Trädet gås igenom igen (nya kataloger får
//!   watches) och [`FsSignal::Overflow`] ger ett pass direkt.
//! - Gränsen `fs.inotify.max_user_watches` (ENOSPC) vid start ger ett fel (anroparen
//!   faller tillbaka på polling med en varning); under körning [`FsSignal::Failed`].
//!
//! inotify-handtaget läses icke-blockerande i en egen tråd (100 ms mellan försöken när
//! inget händer). Tråden avslutas när [`EventSource`] släpps eller mottagaren stängs.

use std::path::Path;

use tokio::sync::mpsc::UnboundedSender;

use crate::crawler::Filters;

/// Signal från händelsekällan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsSignal {
    /// Något i trädet ändrades.
    Changed,
    /// Kön flödade över; händelser har tappats.
    Overflow,
    /// Källan slutade fungera (orsak); bara polling gäller härefter.
    Failed(String),
}

/// En körande händelsekälla; stoppas när värdet släpps.
#[derive(Debug)]
pub struct EventSource {
    /// Antal kataloger med watch vid start.
    pub watches: usize,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for EventSource {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Startar inotify för `root`.
#[cfg(target_os = "linux")]
pub fn start(
    root: &Path,
    filters: Filters,
    tx: UnboundedSender<FsSignal>,
) -> std::io::Result<EventSource> {
    linux::start(root, filters, tx)
}

/// inotify finns bara på Linux.
#[cfg(not(target_os = "linux"))]
pub fn start(
    _root: &Path,
    _filters: Filters,
    _tx: UnboundedSender<FsSignal>,
) -> std::io::Result<EventSource> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "inotify is only available on Linux",
    ))
}

/// Sant om felet betyder att inotify-gränsen är nådd (ENOSPC för watches, EMFILE för
/// instanser, ENOMEM).
pub fn is_limit_error(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(28 | 24 | 12))
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::{HashMap, HashSet};
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use inotify::{EventMask, Inotify, WatchDescriptor, WatchMask};
    use tokio::sync::mpsc::UnboundedSender;

    use super::{EventSource, FsSignal, is_limit_error};
    use crate::crawler::Filters;

    struct Watcher {
        ino: Inotify,
        root: PathBuf,
        filters: Filters,
        dirs: HashMap<WatchDescriptor, String>,
        visited: HashSet<PathBuf>,
    }

    fn mask() -> WatchMask {
        WatchMask::CREATE
            | WatchMask::CLOSE_WRITE
            | WatchMask::MODIFY
            | WatchMask::ATTRIB
            | WatchMask::DELETE
            | WatchMask::MOVED_FROM
            | WatchMask::MOVED_TO
            | WatchMask::DELETE_SELF
            | WatchMask::MOVE_SELF
            | WatchMask::ONLYDIR
    }

    fn join(rel: &str, name: &str) -> String {
        if rel.is_empty() {
            name.to_owned()
        } else {
            format!("{rel}/{name}")
        }
    }

    impl Watcher {
        /// Lägger till watches för `abs` och alla kataloger under den som crawlningen
        /// går ner i. Fel för enskilda kataloger (borttagen, ingen åtkomst) hoppas över;
        /// bara gränsfel avbryter.
        fn add_tree(&mut self, abs: &Path, rel: &str) -> io::Result<()> {
            let mut stack = vec![(abs.to_path_buf(), rel.to_owned())];
            while let Some((dir, rel)) = stack.pop() {
                match self.ino.watches().add(&dir, mask()) {
                    Ok(wd) => {
                        self.dirs.insert(wd, rel.clone());
                    }
                    Err(e) if is_limit_error(&e) => return Err(e),
                    Err(e) => {
                        tracing::debug!(path = %dir.display(), error = %e, "cannot watch directory");
                        continue;
                    }
                }
                let Ok(rd) = std::fs::read_dir(&dir) else {
                    continue;
                };
                for entry in rd.flatten() {
                    let Ok(ft) = entry.file_type() else { continue };
                    let name = entry.file_name();
                    let Some(name) = name.to_str() else { continue };
                    let child_rel = join(&rel, name);
                    let path = entry.path();
                    let is_dir = if ft.is_symlink() {
                        self.filters.follows_symlinks()
                            && path.is_dir()
                            && std::fs::canonicalize(&path).is_ok_and(|c| self.visited.insert(c))
                    } else {
                        ft.is_dir()
                    };
                    if is_dir && !self.filters.skips_dir(name, &child_rel) {
                        stack.push((path, child_rel));
                    }
                }
            }
            Ok(())
        }
    }

    pub(super) fn start(
        root: &Path,
        filters: Filters,
        tx: UnboundedSender<FsSignal>,
    ) -> io::Result<EventSource> {
        let ino = Inotify::init()?;
        let mut w = Watcher {
            ino,
            root: root.to_path_buf(),
            filters,
            dirs: HashMap::new(),
            visited: HashSet::new(),
        };
        if let Ok(c) = std::fs::canonicalize(root) {
            w.visited.insert(c);
        }
        w.add_tree(root, "")?;
        if w.dirs.is_empty() {
            return Err(io::Error::other(format!("cannot watch {}", root.display())));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let source = EventSource {
            watches: w.dirs.len(),
            stop: stop.clone(),
        };
        std::thread::Builder::new()
            .name("docmirror-inotify".to_owned())
            .spawn(move || run(w, tx, stop))?;
        Ok(source)
    }

    fn run(mut w: Watcher, tx: UnboundedSender<FsSignal>, stop: Arc<AtomicBool>) {
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            if stop.load(Ordering::SeqCst) || tx.is_closed() {
                return;
            }
            let mut changed = false;
            let mut overflow = false;
            let mut failed: Option<String> = None;
            let mut new_dirs: Vec<(PathBuf, String)> = Vec::new();
            match w.ino.read_events(&mut buf) {
                Ok(events) => {
                    let mut any = false;
                    for ev in events {
                        any = true;
                        if ev.mask.contains(EventMask::Q_OVERFLOW) {
                            overflow = true;
                            continue;
                        }
                        if ev.mask.contains(EventMask::IGNORED) {
                            w.dirs.remove(&ev.wd);
                            continue;
                        }
                        if ev.mask.contains(EventMask::UNMOUNT) {
                            failed = Some("source file system was unmounted".to_owned());
                            continue;
                        }
                        let Some(dir_rel) = w.dirs.get(&ev.wd) else {
                            continue;
                        };
                        let Some(name) = ev.name else {
                            // Händelse på själva katalogen.
                            if ev
                                .mask
                                .intersects(EventMask::DELETE_SELF | EventMask::MOVE_SELF)
                            {
                                changed = true;
                            }
                            continue;
                        };
                        let Some(name) = name.to_str() else {
                            changed = true;
                            continue;
                        };
                        let rel = join(dir_rel, name);
                        let is_dir = ev.mask.contains(EventMask::ISDIR);
                        if w.filters.ignores_change(name, &rel, is_dir) {
                            continue;
                        }
                        changed = true;
                        if is_dir && ev.mask.intersects(EventMask::CREATE | EventMask::MOVED_TO) {
                            new_dirs.push((w.root.join(&rel), rel));
                        }
                    }
                    if !any {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    let _ = tx.send(FsSignal::Failed(format!("cannot read inotify events: {e}")));
                    return;
                }
            }
            if overflow {
                let root = w.root.clone();
                new_dirs.clear();
                new_dirs.push((root, String::new()));
            }
            for (abs, rel) in new_dirs {
                if let Err(e) = w.add_tree(&abs, &rel) {
                    failed = Some(format!(
                        "inotify watch limit reached ({e}); raise fs.inotify.max_user_watches"
                    ));
                    break;
                }
            }
            let signal = match (failed, overflow, changed) {
                (Some(reason), _, _) => Some(FsSignal::Failed(reason)),
                (None, true, _) => Some(FsSignal::Overflow),
                (None, false, true) => Some(FsSignal::Changed),
                _ => None,
            };
            if let Some(s) = signal {
                let fatal = matches!(s, FsSignal::Failed(_));
                if tx.send(s).is_err() || fatal {
                    return;
                }
            }
        }
    }
}
