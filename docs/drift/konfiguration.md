# Configuration

Purpose: where the configuration comes from, which environment variables apply and what the healthcheck checks. Every key with its default value is in `config.toml` in the root.

`config.toml` in the project root is a documented example file that exactly matches the default values (checked by a unit test). It is mounted at `/config/config.toml`. Precedence: default values < file < environment variables (`DOCMIRROR_CONFIG`, `DOCMIRROR_SOURCE_URL_BASE`, `DOCMIRROR_NO_SVG`, `DOCMIRROR_NO_VLM`, `DOCMIRROR_VLM_MODEL` (`--model`), `DOCMIRROR_VLM_URL`, `DOCMIRROR_SVG_URL`, `DOCMIRROR_SVG_TIMEOUT_SECS`, `DOCMIRROR_DOCLING_BACKEND`, `DOCMIRROR_LOG_FORMAT`, `DOCMIRROR_LOG_LEVEL`, `DOCMIRROR_WATCH_EVENTS` (`watch --events`), `DOCMIRROR_MODEL_GATE` (`--model-gate`, sets `vlm.gate.backend` and `svg.gate.backend`), `TZ` (time zone for `watch.full_reconcile_at`, POSIX string); API keys only from the environment: `DOCMIRROR_VLM_API_KEY`, `DOCMIRROR_SVG_API_KEY`) and CLI flags.

`docmirror healthcheck` reads the configuration (an explicit `--config` must exist; otherwise `/config/config.toml` if it exists, otherwise default values), validates it, prints `ok` and exits with code 0. On error the cause is logged and the code is 1.

`docmirror healthcheck --watch` additionally checks the status file from `watch` (`watch.status_file`, default `<state_dir>/watch-status.json`): code 1 if it is missing, if `watch` has stopped or if the heartbeat is older than `stale_after_secs` (3 × the poll interval, at least 300 s).

The `[watch]` section in `config.toml`: `poll_interval_secs` (60), `settle_secs` (10), `events` (`auto`|`on`|`off`), `event_debounce_ms` (2000), `full_reconcile_at` (`"03:00"` or `"off"`), `full_reconcile_interval_secs` (0 = the time of day applies), `prune` (true), `max_delete_ratio` (0.2), `max_delete_floor` (10), `status_file` (`"watch-status.json"`, relative to `state_dir`; empty = off).

The `[vlm.gate]` and `[svg.gate]` sections (WP11.2): `backend` (`none`|`vllm-sleep`), `idle_secs` (600; 0 = never sleep during the run), `wake_timeout_secs` (120). In compose everything is controlled with `MODEL_GATE` in `.env` ([crates/docmirror/docs/modellgrind.md](../../crates/docmirror/docs/modellgrind.md), [0120](../beslut/0120-modellgrind-vllm-somn.md)).

## Keys added by decisions

- Size limits: `max_file_size` (512 MiB), `docling.max_response_bytes` (256 MiB) and `svg.max_svg_bytes` ([0105](../beslut/0105-review-14-storleksgranser.md)).
- `shutdown_grace_secs` (60) on SIGTERM/SIGINT ([0100](../beslut/0100-review-09-sigterm.md)); `exclude_case_insensitive` ([0098](../beslut/0098-review-07-exclude-nfc.md)).
- `vlm.min_chars_per_page` (50) ([0057](../beslut/0057-routing-textlager.md)), `vlm.model` ([0054](../beslut/0054-modellval-granite-model.md)), `vlm.fine_route` ([0008](../beslut/0008-fine-route-for-alla-sidor.md)).
- `docling.skip_page_furniture` ([0048](../beslut/0048-mappning-doclingdocument.md)), `ocr_engine`/`ocr_lang` ([0010](../beslut/0010-ocr-tesseract-swe.md)).
- `images`: the classification ([0064](../beslut/0064-bildklassificering.md)); `svg.model_repo`, `svg.retry_temperature` and `svg_params` ([0069](../beslut/0069-svg-params.md), [0017](../beslut/0017-svg-retry-temperature.md)).
- `http.max_retries`, `backoff_initial_ms`, `backoff_max_ms` ([0043](../beslut/0043-omforsok.md)), `http.extra_ca_file` and API keys ([0109](../beslut/0109-fjarrmotorer-och-tls.md)).
- Recommended timeouts on CPU: `docling.vlm_timeout` (`DOCLING_VLM_TIMEOUT`) 600 s for 500M and 1200 s for 2B, `svg.timeout_secs` 7200 (`CPU_SVG_TIMEOUT_SECS`).
- `[watch]`: [crates/docmirror/docs/watch.md](../../crates/docmirror/docs/watch.md).

## Source address, exclusions and size limit

**`SOURCE_URL_BASE`** is the original's address *as the user reaches it*, not the container's `/src`. It becomes the base for `source_url` in every `.md`, e.g. `file://filserver.example/projekt/`, `\\filserver\projekt\` or an `https://` address. If it is missing, the relative `source_path` is used and a warning is logged.

Exclusions: `exclude = ["känsligt/**"]` in `config.toml`, or a `.docmirror-ignore` file in a directory (the whole directory is skipped). Excluded files get no `.md`, and earlier output for them is deleted. Patterns and paths are compared in Unicode NFC and (by default, `exclude_case_insensitive = true`) case-insensitively. A reserved name in the source root (`_assets`, `_index.jsonl`) that is excluded does not stop the run.

**Size limit:** source files larger than `max_file_size` (default 512 MiB) are not converted. They get an `.md` with status `unsupported` and the reason "filen är större än max_file_size" ("the file is larger than max_file_size"). Responses from Docling are limited by `docling.max_response_bytes` (256 MiB).

## Where the settings are set

| Where | What |
|---|---|
| `.env` | The repo's `compose.yaml`: from `.env.example` (`SRC_PATH`, `DST_PATH`, `SOURCE_URL_BASE`, `GRANITE_MODEL`, GPU memory fractions, `MODEL_GATE`, CPU and remote engines). The standalone stack: from [`deploy/env.example`](../../deploy/env.example) (additionally `STATE_PATH`, `DOCMIRROR_UID`/`GID`, `COMPOSE_PROFILES`, `DOCMIRROR_NO_VLM`/`NO_SVG`, `FETCH_MODELS`). Never checked in |
| [`config.toml`](../../config.toml) | All settings with comments; the file is exactly the default values and is baked into the image at `/config/config.toml`. Your own file is mounted on top |
| Environment (`DOCMIRROR_*`) and flags | Override the file, see the list above |
