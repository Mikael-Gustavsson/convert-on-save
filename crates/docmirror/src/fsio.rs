//! Filsystemhjälpare: atomisk skrivning (temporärfil i samma katalog + `fsync` +
//! `rename`), städning av kvarlämnade temporärfiler och SHA-256 av filer.
//!
//! Temporärfiler heter `.docmirror-tmp-<16 hex>` och skapas alltid i målfilens katalog,
//! eftersom `rename` bara är atomisk inom samma filsystem (invariant 13 i `docs/kontrakt/utdata.md`).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// Prefix för alla temporärfiler som `docmirror` skapar.
pub const TEMP_PREFIX: &str = ".docmirror-tmp-";

/// Skriver `bytes` till `path` atomiskt: först till en temporärfil i samma katalog,
/// som synkas till disk och sedan döps om till `path`. Föräldrakatalogen skapas vid
/// behov och synkas efter `rename` (på Unix), så att namnbytet överlever ett strömavbrott.
///
/// Vid fel tas temporärfilen bort (så långt det går); en läsare ser alltid antingen
/// den gamla eller den nya filen, aldrig en halvskriven.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    fs::create_dir_all(&dir)?;

    let (tmp_path, mut file) = create_temp_file(&dir)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp_path, path)?;
        sync_dir(&dir)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    result
}

/// Skapar en ny, unik temporärfil i `dir` (`create_new`, så att en befintlig fil
/// aldrig skrivs över).
fn create_temp_file(dir: &Path) -> io::Result<(PathBuf, File)> {
    for _ in 0..16 {
        let mut buf = [0u8; 8];
        getrandom::fill(&mut buf).map_err(io::Error::other)?;
        let name = format!("{TEMP_PREFIX}{}", hex(&buf));
        let candidate = dir.join(name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not create a unique temporary file",
    ))
}

/// Synkar en katalog så att namnbyten i den blir beständiga. Ingen effekt utanför Unix
/// (`docmirror` körs i Linux-containern; på andra plattformar går kataloger inte att öppna).
pub fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        File::open(dir)?.sync_all()?;
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
    Ok(())
}

/// Hittar alla kvarlämnade temporärfiler (`.docmirror-tmp-*`) under `root`, rekursivt.
/// Symlänkar följs inte. Resultatet är sorterat. En saknad `root` ger en tom lista.
pub fn find_temp_files(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    if root.symlink_metadata().is_err() {
        return Ok(found);
    }
    walk(root, &mut |path, is_dir| {
        if !is_dir && is_temp_name(path) {
            found.push(path.to_path_buf());
        }
    })?;
    found.sort();
    Ok(found)
}

/// Tar bort alla kvarlämnade temporärfiler under `root` och returnerar dem som togs bort.
pub fn cleanup_temp_files(root: &Path) -> io::Result<Vec<PathBuf>> {
    let found = find_temp_files(root)?;
    for path in &found {
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
    }
    Ok(found)
}

/// Sant om filnamnet (sista komponenten) börjar med [`TEMP_PREFIX`].
pub fn is_temp_name(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with(TEMP_PREFIX))
}

/// Går igenom `root` rekursivt utan att följa symlänkar och anropar `visit(path, is_dir)`
/// för varje post (kataloger anropas innan deras innehåll). Symlänkar rapporteras som
/// filer (`is_dir == false`).
pub fn walk(root: &Path, visit: &mut dyn FnMut(&Path, bool)) -> io::Result<()> {
    let mut entries: Vec<_> = fs::read_dir(root)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let is_dir = entry.file_type()?.is_dir();
        visit(&path, is_dir);
        if is_dir {
            walk(&path, visit)?;
        }
    }
    Ok(())
}

/// SHA-256 av `bytes` som 64 gemena hexsiffror.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// SHA-256 av filen på `path` som 64 gemena hexsiffror (läses strömmande).
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_atomic_creates_parents_and_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("a/b/fil.md");
        write_atomic(&target, b"first").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"first");
        write_atomic(&target, b"second").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"second");
        // Inga temporärfiler kvar.
        assert!(find_temp_files(dir.path()).unwrap().is_empty());
        let names: Vec<_> = fs::read_dir(dir.path().join("a/b"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec!["fil.md"]);
    }

    #[test]
    fn write_atomic_failure_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        // Målet är en befintlig katalog med innehåll: rename misslyckas.
        let target = dir.path().join("occupied");
        fs::create_dir_all(target.join("inner")).unwrap();
        assert!(write_atomic(&target, b"x").is_err());
        assert!(find_temp_files(dir.path()).unwrap().is_empty());
    }

    #[test]
    fn cleanup_removes_temp_files_recursively() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("x/y")).unwrap();
        fs::write(root.join(".docmirror-tmp-1"), b"").unwrap();
        fs::write(root.join("x/y/.docmirror-tmp-abc"), b"").unwrap();
        fs::write(root.join("x/keep.md"), b"").unwrap();
        fs::write(root.join("x/docmirror-tmp-not-prefixed"), b"").unwrap();
        let removed = cleanup_temp_files(root).unwrap();
        assert_eq!(removed.len(), 2);
        assert!(root.join("x/keep.md").exists());
        assert!(root.join("x/docmirror-tmp-not-prefixed").exists());
        assert!(find_temp_files(root).unwrap().is_empty());
        assert!(
            cleanup_temp_files(&root.join("missing"))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn sha256_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("f");
        fs::write(&p, b"abc").unwrap();
        assert_eq!(sha256_file(&p).unwrap(), sha256_hex(b"abc"));
    }
}
