# Kodkonventioner

Syfte: regler för all kod i repot. Beroendelistan med motiveringar står i [crates/docmirror/docs/crates.md](../../crates/docmirror/docs/crates.md).

- `cargo fmt`, `cargo clippy --all-targets -- -D warnings` och `cargo test` ska vara gröna före varje commit (pre-commit-hooken och CI kör dem i container).
- Workspace-lints i `Cargo.toml`: `unsafe_code = "forbid"`, `clippy::unwrap_used` m.fl. Ingen `unsafe` utan motivering och beslut.
- **Inga nya crates utan motivering** i commit-meddelandet. Riktlinjer: `tokio`, `reqwest` (bara `rustls`), `clap`, `serde`/`serde_json`, `toml`, `sha2`, `quick-xml`, `image`, `unicode-normalization`, `getrandom`/`rand`, `tracing`, `resvg`. Inte `serde_yaml` (arkiverat), inga OpenSSL-beroenden.
- `Cargo.lock` checkas in; alla byggen körs med `--locked`. Tredjepartsavbilder låses med tagg + digest.
- **All kod och alla identifierare på engelska; dokumentation och kommentarer på svenska.** Fel- och loggmeddelanden på engelska.
- `anyhow` i binär-/kommandolagret, `thiserror` för typade fel i biblioteksmoduler, `tracing` för loggning (JSON-rader till stdout och `/state/logs/`).
- Nya beteenden har tester; krav-ID (t.ex. `FR-12`) står i testnamnet eller en kommentar. Docling och `svg-worker` mockas (t.ex. `wiremock`) med fixtures från `tests/fixtures/docling-responses/`.
- Testdata är syntetisk. Filnamn som bara skiljer i skiftläge eller NFC/NFD skapas i testerna inne i Linux-containern (de kan inte checkas ut på Windows).
