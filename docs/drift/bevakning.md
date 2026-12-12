# Operations: watching and one-off runs

Purpose: how `docmirror watch` mirrors changes continuously, when `convert` is used, and what applies to state, signals and errors. The commands below apply to the repo's `compose.yaml`. In the standalone [`deploy/compose.yaml`](../../deploy/compose.yaml) the service is simply called `docmirror` (see [deploy/README.md](../../deploy/README.md)). The configuration keys: [konfiguration.md](konfiguration.md), section `[watch]`. Decisions: [0117](../beslut/0117-watch-drift.md), [0118](../beslut/0118-ingen-nattlig-timer.md), [0120](../beslut/0120-modellgrind-vllm-somn.md).

## Watching (`docmirror watch`)

The default is a long-lived service that mirrors changes continuously (WP11). It runs the same incremental pass as `convert`: one at startup, then after each file event or poll timer, and a full reconciliation (SHA-256 of all files) every night.

```sh
docker compose --profile cpu up -d docmirror-watch-cpu        # gpu: docmirror-watch,
                                                              # cpu-vlm: docmirror-watch-cpu-vlm,
                                                              # mock: docmirror-watch-mock
docker compose --profile cpu logs -f docmirror-watch-cpu      # one "watch pass finished" line per pass
docker compose --profile cpu exec docmirror-watch-cpu /docmirror healthcheck --watch
docker compose --profile cpu stop docmirror-watch-cpu         # SIGTERM: checkpoint, code 0
```

The services have `restart: unless-stopped`, `init: true` and `stop_grace_period: 90s`, and therefore start again after a Docker restart. The same works with `docker compose run`: `docker compose --profile cpu run --rm docmirror-cpu watch /src /dst [--poll-interval 60] [--settle 10] [--events auto|on|off] [--no-prune]`.

- **How changes are detected.** Polling works everywhere. A pass over 20,000 unchanged files takes about 1 s on a local Linux disk or a named volume, but about 1 minute through a Windows bind mount in Docker Desktop. There, `watch.poll_interval_secs` should be at least 10 times the pass time. File events (inotify) are used automatically (`watch.events = "auto"`) when `SRC` is on a local Linux file system (ext4, xfs, btrfs, tmpfs, a named volume). A pass then starts about 2 s after the change. **Windows paths in Docker Desktop (9p), macOS (virtiofs), SMB/CIFS and NFS give no reliable events**, so only polling applies there (see [utredning-bevakning.md](../utredning-bevakning.md)).
- **Settle time.** A file changed within the last `watch.settle_secs` (10 s) is not converted yet. The old `.md` stays, and a new pass runs once the file has been still. This catches Office files saved in several steps and large copies that are still growing.
- **Nightly reconciliation.** Every night at `watch.full_reconcile_at` (03:00) all source files are compared by SHA-256 instead of size and mtime. The time is local according to `TZ`. The image has no time zone database, so compose sets a POSIX string (`WATCH_TZ`, default `CET-1CEST,M3.5.0,M10.5.0/3`, Swedish time with daylight saving time). On a Linux host you can instead mount `/etc/localtime:ro`, or `/usr/share/zoneinfo:ro` and set `TZ=Europe/Stockholm`. With `full_reconcile_interval_secs` it becomes a fixed interval instead.
- **Deletion and guard.** Vanished sources are deleted (`watch.prune = true`). If a pass would delete more than `max_delete_ratio` (20 %) of the documents (and more than `max_delete_floor`, 10), or if `SRC` is empty while the index has documents (unmounted disk), nothing is deleted. The pass logs an error and the output stays. If the deletion is intended, run `docmirror convert /src /dst --prune` once by hand.
- **Status and health.** `/state/watch-status.json` contains the latest pass (number of files, converted, deferred, deleted, errors), the next nightly reconciliation and a heartbeat every 30 seconds. `docmirror healthcheck --watch` (the compose healthcheck) returns code 1 if the file is missing or the heartbeat is older than `stale_after_secs` (3 × the poll interval, at least 300 s). The run log is one file per day, `/state/logs/watch-<date>.jsonl`.
- **Errors.** If `SRC` is missing or docling does not respond, the pass is logged as an error and retried at the next trigger. Errors in `DST`, index or journal terminate the service (code 1), and Docker restarts it.
- **Putting the model services to sleep (GPU).** With `MODEL_GATE=vllm-sleep` in `.env`, `granite-vlm` and `svg-worker` start with vLLM's sleep mode. `watch` wakes them before a scanned document or diagram is sent and puts them to sleep after `idle_secs` (600 s) without work; `convert --sleep-after` puts them to sleep when the run is finished. The default is `none` (always awake); sleep mode is not yet verified on GPU ([decision 0120](../beslut/0120-modellgrind-vllm-somn.md)).

## One-off runs with `convert`

Nightly runs with a timer on the host (systemd, Task Scheduler) are no longer supported; `watch` does that job ([decision 0118](../beslut/0118-ingen-nattlig-timer.md)). `docmirror convert` remains for one-off runs: the initial fill of a large `DST`, an intended deletion after the guard has tripped (`--prune`), `--force` after a tool change, and in the release check.

**Stop watching first.** `convert` and `watch` against the same `DST` and `state` must not run at the same time; there is no lock yet ([oppna-fragor.md](../oppna-fragor.md)).

```sh
docker compose --profile cpu stop docmirror-watch-cpu
docker compose --profile cpu run --rm docmirror-cpu convert /src /dst --prune
```

Flags: `--force` (rewrite all `.md`), `--prune` (delete output for sources that have vanished), `--dry-run`, `--workers N`. Exit code 0 = everything succeeded, 2 = some file got `failed` (retried on the next run), 1 = the run was aborted.

Run logs (`run-<time>.jsonl`) and the journal live in `state` (`/state`), never in `DST`.

**One state directory per `DST`.** The journal in `state` belongs to a specific `DST` (`dst_id` in `_index.jsonl`). If the same state points to a different `DST`, the run aborts with an error; use a separate volume or directory per `DST`, or `convert --discard-journal` if the old journal is to be discarded. `state_dir` must not be inside `SRC` or `DST` (checked on canonical paths).

**Signals.** `docker compose stop` and Ctrl-C send SIGTERM/SIGINT (via `init: true`). docmirror then starts no new files, lets ongoing ones finish within `shutdown_grace_secs` (60 s; compose waits `stop_grace_period: 90s`), writes a checkpoint and exits with exit code 130. After SIGKILL or a power failure, the next run restores the state from the journal and the reconciliation.

Directories and files in `SRC` that cannot be read are listed as warnings, and their output is kept even with `--prune`. If an `.md` cannot be written (e.g. a name that is too long), the file is listed as failed (exit code 2) and retried on the next run.

## Check

```sh
docker compose --profile cpu run --rm --no-deps docmirror-cpu check /dst   # the invariants, code 0 or 1
```
