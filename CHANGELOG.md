# Changelog

All notable changes to `docmirror` are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). The format of the source
line, location markers, image-text blocks and `_index.jsonl` is a public interface and is
versioned separately with `schema` in the `_meta` record.

## [Unreleased]

### Added

- README: "What to expect", a first run on real documents from local copy to an AI
  agent's answer, with a measured conversion pace. Quickstart: how to mirror documents
  from Teams, SharePoint or OneDrive.

### Changed

- **The release check runs on GitHub** (decision 0124): the workflow `release-check.yml`
  runs `scripts/release-check.sh --watch` on every push to `main` that changes more than
  documentation. `scripts/release-gate.sh` passes a commit when such a run is green for
  it, or for an earlier commit that differs only in documentation; the release agent and
  the release workflow both require it. The release agent no longer runs the check
  locally.
- **`examples/skills/docmirror-search`** finds more and cites better: it sets a UTF-8
  locale, without which `grep -i` can miss words with `å`, `ä` or `ö` in another case, uses
  `grep` where `rg` is not installed, warns when the mirror is incomplete, groups copies
  of the same text and looks for sources that contradict the first answer.

## [0.1.2] - 2026-12-12

GPU as a standard way to run, an example skill for searching the mirror, and the user
documentation in English. The program is unchanged since 0.1.1.

### Added

- **GPU as a standard way to run** (decision 0123): `deploy/compose.gpu.yaml` and
  `deploy/env.gpu.example`, a standalone stack for users with an NVIDIA GPU, without a
  clone. Granite Docling V2 (`granite-gpu`, vLLM v0.35.0) and Unlimited-SVG (`svg-gpu`,
  vLLM v0.33.0 with the processor patch, built on the user's machine from the release tag
  through a git build context) in the profiles `vlm` and `svg`. Release files
  `compose.gpu.yaml`, `env.gpu.example` and `GPU.md`.
- **`examples/skills/docmirror-search`**: an example skill that instructs an agent how
  to search `DST` and cite each finding against the original in `SRC` (`source_url` and
  page, slide or sheet), linked from the README.
- `docs/drift/gpu.md`: requirements, setup and five checks that validate a GPU setup on
  the demo corpus, and the issue template "GPU setup report".
- `scripts/release-check.sh` step k and the release workflow check the version
  references and `config` of `compose.gpu.yaml` for all modes.

### Changed

- **Documentation in English** (decision 0122): `README.md`, this changelog,
  `deploy/README.md` (`QUICKSTART.md`), `deploy/env.example`, the release notes, the
  diagrams and the user-facing documents in `docs/` (architecture, output contract,
  operations, development, open questions, results). Decisions and internal working
  documents stay in Swedish. File names are unchanged.

## [0.1.1] - 2026-12-12

Delivery release: `docmirror` can be run without cloning the repository. The program is
unchanged since 0.1.0; what is new is the images on ghcr.io, a standalone compose file
and the user documentation (decision 0121).

### Added

- **Images on ghcr.io** (`linux/amd64`): `ghcr.io/mikael-gustavsson/docmirror`,
  `docmirror-granite-cpu` and `docmirror-svg-cpu`, tagged `<version>`,
  `<major>.<minor>` and `latest`. They are published by the new workflow
  `.github/workflows/release.yml` when a release is published.
- **`deploy/compose.yaml`**: a standalone stack for users, without `build:` and
  development services. `docmirror watch` and `docling` start with `docker compose up -d`.
  Granite Docling V2 and Unlimited-SVG on CPU are the add-on profiles `vlm` and `svg`,
  and `fetch-models` downloads only the models that are needed (`FETCH_MODELS`).
  `/state` is a directory (`STATE_PATH`), and the user is set with
  `DOCMIRROR_UID`/`DOCMIRROR_GID`.
- **`deploy/env.example`** with ready-made modes, and **`deploy/README.md`**, a
  quickstart for Linux, macOS and Windows.
- **Release files:** `compose.yaml` (own images pinned by digest), `env.example`,
  `QUICKSTART.md` and `docmirror-demo.tar.gz` (the test corpus). The workflow smoke-tests
  the stack with the published images before the files are uploaded.
- **`scripts/release-check.sh` step k (`deploy`)**: the standalone stack in an empty
  directory with the locally built image. Checks the version tags, `config` for all
  modes, that the watcher becomes healthy, the invariants, a search, and that a second
  run converts 0 files.
- `docs/drift/bevakning.md` (operating with `watch` and `convert`, previously in the
  README).

### Changed

- **README** is now a landing page for users: getting started from the release, how it
  works, output, known limitations and a documentation map. Profiles, measured CPU
  times, remote engines, configuration, running from source and evaluation have moved to
  `docs/drift/` and `docs/utveckling/`.
- The release agent writes the notes for users ("Run this version" first), waits for the
  workflow and checks that the images can be pulled anonymously.
- The repository is public.

### Fixed

- The README claimed under Known limitations that there was no real-time update
  (inotify), and the item "Errors." in the watching section was cut off.

### Known limitations

- `convert` and `watch` must not run against the same `DST` at the same time (no lock
  yet). The quickstart says to stop the watcher first.
- The images exist only for `linux/amd64`; `docling-rs-serve` has no arm64 build.
- The GPU stack is not published and requires a clone. It has still not been run on a
  GPU.

## [0.1.0] - 2026-12-12

First release (PoC): a read-only source tree is mirrored to Markdown with SVG images and a
metadata index, searchable with `rg` without a vector database. Mirroring runs as a
long-lived watcher (`docmirror watch`) or as a one-off run (`convert`). The models can run
on GPU, on CPU or on a remote machine. Verified on CPU and against mocks; the GPU parts
(Granite Docling V2, Unlimited-SVG, vLLM's sleep mode) are defined but not run on a GPU
(see Known limitations).

### Added

- **Step 0 (#1):** survey of docling-rs-serve 2.100.1 (API, images, provenance, OCR in
  Swedish) and the model servers; version pinning of vLLM, Granite Docling V2,
  Unlimited-SVG, docling-serve and the Rust image (`docs/steg0-*.md`); real Docling
  responses as mock data.
- **WP1 (#2):** Cargo workspace and CLI (`convert`, `healthcheck`), typed configuration
  (`config.toml` = defaults), multi-stage build (`lint`, `test`, `runtime` as
  `FROM scratch` with a static musl binary and user 65532), `compose.yaml` with the
  profiles `gpu`, `cpu`, `docling-py`, `fetch-models` and `dev`, pre-commit hook and CI.
- **WP2 (#3):** deterministic synthetic test corpus (18 files: PDF with a text layer,
  scanned PDF, DOCX, PPTX, XLSX, HTML, multi-page TIFF, photo, diagram, exclusions,
  unsupported formats) and 25 search questions with expected source and location.
- **WP3 (#4):** paths (NFC, collisions with a `~<id>` suffix, reserved names,
  `source_url`), atomic writes, random 128-bit ids, `_index.jsonl`, a journal in
  `/state` and reconciliation.
- **WP4 (#5):** crawler (`exclude`, `.docmirror-ignore`, hidden and temporary files),
  router, writer (front matter, source line, `docmirror:loc` markers, image-text
  blocks), incremental pipeline with `--force`, `--force-svg`, `--prune`, `--dry-run`,
  and `invariants::check`.
- **WP5 (#6):** Docling client for `rs` and `py` with retries, timeouts and a
  concurrency limit; mapping of DoclingDocument with page, slide and sheet markers;
  multi-page TIFF split per page; text normalization (NFC, ligatures, hyphenation).
- **WP6 (#7):** the VLM path with Granite Docling V2 (`--model 500m|2b`, model check
  against `/v1/models` before the first write), rerouting of scanned PDFs, `mock-openai`
  and the profile `mock` for the VLM and SVG paths without a GPU.
- **WP7 (#8):** image classification (diagram/photo), preprocessing like
  Unlimited-SVG's reference client, SVG generation with validation, one retry and
  fallback to the original raster (`vector_failed`), deduplication on `svg_params`,
  `<metadata>` with the asset id, and `docker/svg-worker.Dockerfile` with the processor
  patch verified at build time.
- **WP8 (#9):** `docmirror evaluate` with a report (throughput, status distribution,
  SVG statistics, image text as `<text>`, original next to rendered SVG), the search and
  traceability test, and `--fail-under`.
- **WP9 (#10):**
  - `scripts/release-check.sh`: git check, `compose config` for all profiles,
    `lint`/`test`/`runtime`/`mock-openai` build with a check that the runtime image has
    no shell, integration tests, end-to-end in the profiles `cpu` and `mock`
    (`MOCK_SVG=ok` and `broken`), optional `--with-svg-worker` and `--gpu`; summary in
    `release-check-summary.md`.
  - Release agent `.claude/agents/release.md` (tag and GitHub release only when
    everything is green).
  - `docmirror check DST`: checks the `DST` invariants (exit code 1 on violation), for
    operations and the release check.
  - `docmirror evaluate --report-label LABEL`: the report is named
    `eval-<date>-<label>.md`, so that the reports in `reports/` are unedited output.
  - Full license texts for third-party crates in the runtime image
    (`/licenses/THIRD-PARTY-LICENSES.txt`, cargo-about 0.9.3 with `about.toml`).
  - Ignored GPU test `gpu_live_svg` (real `svg-worker`).
  - `README.md` and this changelog.

- **WP11 step 11.2 (#12):** model gate (`clients::gate`) that wakes `granite-vlm` and
  `svg-worker` with vLLM's sleep mode before VLM or SVG work is sent and puts them to
  sleep (`POST /sleep?level=1&mode=wait`) after `idle_secs` without calls. New sections
  `[vlm.gate]` and `[svg.gate]` (`backend = "none"|"vllm-sleep"`, `idle_secs`,
  `wake_timeout_secs`), the flag `--model-gate` (`DOCMIRROR_MODEL_GATE`) and
  `convert --sleep-after`. A service that does not wake up gives `needs_retry`. Compose:
  `MODEL_GATE=vllm-sleep` starts `granite-vlm` and `svg-worker` with
  `--enable-sleep-mode` and `VLLM_SERVER_DEV_MODE=1` (default `none`). `mock-openai`
  has `/sleep`, `/wake_up` and `/is_sleeping` (`MOCK_WAKE_DELAY_MS`,
  `MOCK_START_ASLEEP`). Not verified on a GPU (`gpu_live_sleep`). Step 11.4
  (`svcctl`) is withdrawn (decision 0119), and nightly runs with a timer are no longer
  supported (decision 0118).
- **WP11 (#12, steps 11.1 and 11.3):** `docmirror watch SRC DST`, a long-lived watcher
  that replaces the nightly timer: a pass at start, on file events (inotify, only on
  local Linux file systems according to `/proc/self/mountinfo`; the crate `inotify`,
  ISC) and on a poll timer (`watch.poll_interval_secs`, 60 s), settle time
  (`watch.settle_secs`, 10 s: young files are deferred and keep their output), at most
  one pending pass, a daily full reconciliation with SHA-256
  (`watch.full_reconcile_at`, 03:00 local time according to POSIX `TZ`, or
  `full_reconcile_interval_secs`), a mass-deletion guard (`max_delete_ratio` 0.2,
  `max_delete_floor` 10, empty `SRC`), the status file `/state/watch-status.json`, one
  run log per day and SIGTERM with a checkpoint. New section `[watch]` in `config.toml`.
- `docmirror healthcheck --watch`: code 1 if the status file is missing or stale.
- Compose: `docmirror-watch`, `docmirror-watch-cpu`, `docmirror-watch-cpu-vlm`,
  `docmirror-watch-mock` (`restart: unless-stopped`), plus `docmirror-watch-live` and
  `itest-watch` (live test in the profile `mock`). README: operating with `watch`; a
  nightly timer (systemd, Task Scheduler) is no longer supported (decision 0118).
- `scripts/release-check.sh --watch` (step j): live test with inotify and with polling,
  and exit code 0 after SIGTERM.
- **WP10 (#11):** Granite Docling V2 and Unlimited-SVG on CPU, in separate images
  `granite-cpu` and `svg-cpu` (python-slim, pinned CPU wheels, user 65532, read-only,
  pytest in the build stage `test`). New profiles: `cpu-vlm`, `cpu-svg`,
  `cpu-vlm-vllm` (Granite in `vllm/vllm-openai-cpu`) and `remote` (remote engines over
  the network `remote`). `mem_limit` per model service.
- Remote engines: `vlm.api_key`/`svg.api_key` from
  `DOCMIRROR_VLM_API_KEY`/`DOCMIRROR_SVG_API_KEY` (Bearer, never logged), `--vlm-url`,
  `--svg-url`, `--svg-timeout-secs`. https with Mozilla's roots built in
  (`webpki-roots`), `SSL_CERT_FILE` and `http.extra_ca_file`.
- `scripts/release-check.sh --cpu-models`: the profile `cpu-vlm` with the real Granite
  500M on CPU (questions, VLM path with `page=1`/`page=2`, invariants). Step b validates
  all ten profiles and two combinations.
- The report `reports/eval-2026-12-11-cpu-vlm.md`.

### Fixed

- A multi-page PDF on the VLM path got only one page marker, because docling-rs's VLM
  path returns empty provenance. It is now converted page by page (`pages=N-N`) and each
  page gets `page=N`. If a page fails, the document becomes `partial`. `mock-openai`
  answers with `<location>` markers.

### Known limitations

- Not yet run on an NVIDIA GPU: `granite-vlm` (vLLM v0.35.0) and `svg-worker`
  (vLLM v0.33.0 + patch) are defined and built but only verified against mocks.
  `gpu_live_granite`, `gpu_live_svg`, the GPU memory split and the evaluation with real
  models (500M versus 2B, SVG quality) are open.
- The quality of Swedish in Granite Docling V2 is unknown (Swedish is not in the model
  card). Standalone images therefore always go native with Tesseract `swe`.
- The `py` backend is tested against a mock, not against a running `docling-serve`.
- The classification thresholds are calibrated on synthetic images.
- vLLM's sleep mode (`MODEL_GATE=vllm-sleep`, WP11.2) is only verified against mocks;
  `gpu_live_sleep` is open. The default is `MODEL_GATE=none`.

[Unreleased]: https://github.com/Mikael-Gustavsson/convert-on-save/compare/v0.1.2...HEAD
[0.1.2]: https://github.com/Mikael-Gustavsson/convert-on-save/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/Mikael-Gustavsson/convert-on-save/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/Mikael-Gustavsson/convert-on-save/releases/tag/v0.1.0
