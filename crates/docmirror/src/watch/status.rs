//! Statusfilen för `watch` (WP11): senaste passet och ett hjärtslag som JSON, skriven
//! atomiskt i `state_dir`. `docmirror healthcheck --watch` läser den: saknad fil eller
//! ett hjärtslag äldre än `stale_after_secs` ger kod 1.

use std::path::Path;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::fsio;
use crate::index::format_timestamp;

use super::tz::unix_secs;

/// Senaste passet.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PassStatus {
    /// `incremental` eller `full`.
    pub kind: String,
    /// Orsak: `start`, `poll`, `event`, `deferred`, `overflow`, `full_reconcile`, `coalesced`.
    pub trigger: String,
    /// Start (RFC 3339, UTC).
    pub started_at: String,
    /// Slut (RFC 3339, UTC).
    pub finished_at: String,
    /// Tid i sekunder.
    pub elapsed_secs: f64,
    /// Filer i crawlningen.
    pub files: usize,
    /// Konverterade filer.
    pub converted: usize,
    /// Oförändrade filer.
    pub unchanged: usize,
    /// Uppskjutna filer (settle).
    pub deferred: usize,
    /// Borttagna dokument.
    pub removed_docs: usize,
    /// Misslyckade filer.
    pub failed: usize,
    /// Orsaken om spärren mot massborttagning slog till.
    pub delete_guard: Option<String>,
    /// Fel som stoppade passet (passet görs om vid nästa utlösare).
    pub error: Option<String>,
}

/// Hela statusfilen.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WatchStatus {
    /// Formatversion.
    pub version: u32,
    /// docmirror-versionen.
    pub docmirror: String,
    /// Processens start.
    pub started_at: String,
    /// Senaste hjärtslag (RFC 3339) och samma tid i sekunder sedan 1970.
    pub heartbeat_at: String,
    /// Se `heartbeat_at`.
    pub heartbeat_unix: i64,
    /// Hälsokontrollen räknar statusen som inaktuell efter så här många sekunder.
    pub stale_after_secs: u64,
    /// `idle`, `running` eller `stopped`.
    pub state: String,
    /// `inotify` eller `polling`.
    pub events: String,
    /// Antal pass sedan start.
    pub passes: u64,
    /// Antal pass i rad som slutat med fel.
    pub consecutive_errors: u64,
    /// Senaste fulla avstämning (RFC 3339).
    pub last_full_at: Option<String>,
    /// Nästa fulla avstämning (RFC 3339).
    pub next_full_at: Option<String>,
    /// Senaste passet.
    pub last_pass: Option<PassStatus>,
}

impl WatchStatus {
    /// Sätter hjärtslaget till `now`.
    pub fn beat(&mut self, now: SystemTime) {
        self.heartbeat_at = format_timestamp(now);
        self.heartbeat_unix = unix_secs(now);
    }

    /// Skriver filen atomiskt.
    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        let mut json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        json.push(b'\n');
        fsio::write_atomic(path, &json)
    }
}

/// Hälsokontrollen: `Ok` med en kort beskrivning, annars `Err` med orsaken.
pub fn check(path: &Path, now: SystemTime) -> Result<String, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read watch status {}: {e}", path.display()))?;
    let s: WatchStatus = serde_json::from_str(&text)
        .map_err(|e| format!("invalid watch status {}: {e}", path.display()))?;
    if s.state == "stopped" {
        return Err("watch has stopped".to_owned());
    }
    let age = unix_secs(now) - s.heartbeat_unix;
    if age > i64::try_from(s.stale_after_secs).unwrap_or(i64::MAX) {
        return Err(format!(
            "watch status is stale: last heartbeat {} ({age} s ago, limit {} s)",
            s.heartbeat_at, s.stale_after_secs
        ));
    }
    Ok(format!(
        "ok: {} passes, state {}, last heartbeat {age} s ago",
        s.passes, s.state
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn wp11_healthcheck_reads_status() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("watch-status.json");
        let now = SystemTime::now();
        assert!(check(&path, now).unwrap_err().contains("cannot read"));
        let mut s = WatchStatus {
            version: 1,
            stale_after_secs: 300,
            state: "idle".to_owned(),
            ..WatchStatus::default()
        };
        s.beat(now - Duration::from_secs(100));
        s.write(&path).unwrap();
        assert!(check(&path, now).is_ok());
        s.beat(now - Duration::from_secs(301));
        s.write(&path).unwrap();
        assert!(check(&path, now).unwrap_err().contains("stale"));
        s.beat(now);
        s.state = "stopped".to_owned();
        s.write(&path).unwrap();
        assert!(check(&path, now).is_err());
        std::fs::write(&path, "{").unwrap();
        assert!(check(&path, now).unwrap_err().contains("invalid"));
    }
}
