//! Levande test av `docmirror watch` (WP11) i profilen `mock`: tjänsten
//! `docmirror-watch-live` bevakar en namngiven volym, och det här testet (tjänsten
//! `itest-watch`) skapar, ändrar och tar bort filer i volymen från en annan container och
//! mäter tiden tills `DST` har uppdaterats.
//!
//! ```sh
//! docker compose --profile mock run --rm itest-watch
//! WATCH_EVENTS=off WATCH_POLL_SECS=5 WATCH_EXPECT=polling \
//!   docker compose --profile mock up -d --force-recreate docmirror-watch-live
//! WATCH_EXPECT=polling docker compose --profile mock run --rm itest-watch
//! docker compose --profile mock down && docker volume rm docmirror_watch-live-src docmirror_watch-live-dst docmirror_watch-live-state
//! ```
//!
//! Miljö: `WATCH_SRC`, `WATCH_DST`, `WATCH_STATUS` (statusfilen), `WATCH_EXPECT`
//! (`inotify` eller `polling`), `WATCH_MAX_LATENCY_SECS` (standard 10).

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn env_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set")))
}

fn wait_for(what: &str, timeout: Duration, cond: impl Fn() -> bool) -> Duration {
    let t0 = Instant::now();
    while !cond() {
        assert!(
            t0.elapsed() < timeout,
            "timed out after {timeout:?} waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    t0.elapsed()
}

fn status(path: &PathBuf) -> serde_json::Value {
    fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(serde_json::Value::Null)
}

#[test]
#[ignore = "kräver profilen mock med docmirror-watch-live (itest-watch)"]
fn watch_mock_live() {
    let src = env_path("WATCH_SRC");
    let dst = env_path("WATCH_DST");
    let status_file = env_path("WATCH_STATUS");
    let expect = std::env::var("WATCH_EXPECT").unwrap_or_else(|_| "inotify".to_owned());
    let max = Duration::from_secs(
        std::env::var("WATCH_MAX_LATENCY_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(10),
    );
    let timeout = max * 3;

    // En fil som alltid ligger kvar (spärren mot massborttagning gäller ett tomt SRC).
    if !src.join("behall.txt").exists() {
        fs::write(src.join("behall.txt"), "ligger kvar\n").unwrap();
    }
    wait_for("watch status", timeout, || {
        status(&status_file)["passes"].as_u64().unwrap_or(0) >= 1
    });
    let st = status(&status_file);
    assert_eq!(st["events"], expect.as_str(), "{st}");

    let run = format!("run-{}", std::process::id());
    let dir = src.join(&run);
    fs::create_dir_all(dir.join("ny")).unwrap();

    // Ny fil (i en ny katalog).
    let t0 = Instant::now();
    fs::write(
        dir.join("ny/a.txt"),
        "Första versionen av bevakningstestet.\n",
    )
    .unwrap();
    let md = dst.join(&run).join("ny/a.txt.md");
    wait_for("new file", timeout, || md.exists());
    let create = t0.elapsed();

    // Ändring.
    std::thread::sleep(Duration::from_millis(1100));
    let t0 = Instant::now();
    fs::write(dir.join("ny/a.txt"), "Andra versionen, ändrad.\n").unwrap();
    wait_for("modified file", timeout, || {
        fs::read_to_string(&md).is_ok_and(|t| t.contains("Andra versionen"))
    });
    let modify = t0.elapsed();

    // Borttagning.
    let t0 = Instant::now();
    fs::remove_file(dir.join("ny/a.txt")).unwrap();
    wait_for("deleted file", timeout, || !md.exists());
    let delete = t0.elapsed();

    eprintln!(
        "watch live ({expect}): create {:.2} s, modify {:.2} s, delete {:.2} s",
        create.as_secs_f64(),
        modify.as_secs_f64(),
        delete.as_secs_f64()
    );
    for (what, d) in [("create", create), ("modify", modify), ("delete", delete)] {
        assert!(d <= max, "{what} took {d:?}, limit {max:?}");
    }
    let _ = fs::remove_dir_all(&dir);
}
