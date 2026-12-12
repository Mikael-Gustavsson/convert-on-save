# Coding conventions

Purpose: rules for all code in the repo. The dependency list with rationales is in [crates/docmirror/docs/crates.md](../../crates/docmirror/docs/crates.md).

- `cargo fmt`, `cargo clippy --all-targets -- -D warnings` and `cargo test` must be green before every commit (the pre-commit hook and CI run them in a container).
- Workspace lints in `Cargo.toml`: `unsafe_code = "forbid"`, `clippy::unwrap_used` and others. No `unsafe` without a rationale and a decision.
- **No new crates without a rationale** in the commit message. Guidelines: `tokio`, `reqwest` (only `rustls`), `clap`, `serde`/`serde_json`, `toml`, `sha2`, `quick-xml`, `image`, `unicode-normalization`, `getrandom`/`rand`, `tracing`, `resvg`. Not `serde_yaml` (archived), no OpenSSL dependencies.
- `Cargo.lock` is checked in; all builds run with `--locked`. Third-party images are locked with tag + digest.
- **All code, identifiers and user-facing documentation in English** (decision [0122](../beslut/0122-dokumentation-pa-engelska.md)); agent instructions, decisions and code comments may be in Swedish. Error and log messages in English.
- `anyhow` in the binary/command layer, `thiserror` for typed errors in library modules, `tracing` for logging (JSON lines to stdout and `/state/logs/`).
- New behaviour has tests; the requirement ID (e.g. `FR-12`) is in the test name or a comment. Docling and `svg-worker` are mocked (e.g. `wiremock`) with fixtures from `tests/fixtures/docling-responses/`.
- Test data is synthetic. File names that differ only in case or NFC/NFD are created in the tests inside the Linux container (they cannot be checked out on Windows).
