# Tester i `crates/docmirror`

Syfte: testkonventioner, testfiler och namn på de tester som körs separat.

## Konventioner

- Nya beteenden har tester; krav-ID (t.ex. `FR-12`) i testnamnet eller en kommentar.
- Docling och `svg-worker` mockas (`wiremock`, eller `mock-openai` in-process via `serve_recorded`) med fixtures från `tests/fixtures/docling-responses/`.
- Regressionstester för granskningsfixarna heter `review_NN_*` ([beslutsindexet](../../../docs/beslut/README.md)); WP10:s sidmarkörer `wp10_vlm_page_markers` (i `src/clients/docling/tests.rs`). Enhetstester ligger i `src/` (`#[cfg(test)]`, ofta `tests.rs` per modul).
- Filnamn som bara skiljer i skiftläge eller NFC/NFD skapas i testet inne i Linux-containern.
- Testdata är syntetisk ([tests/fixtures/AGENTS.md](../../../tests/fixtures/AGENTS.md)).

## Testfiler (`tests/`)

| Fil | Innehåll |
|---|---|
| `pipeline.rs`, `vlm.rs`, `evaluate.rs`, `watch.rs`, `gate.rs`, `remote.rs` | körs i `cargo test` (`remote.rs`: https mot TLS-mockar med `rcgen`/`tokio-rustls`) |
| `docling_live.rs` | `#[ignore]`: `docling_live_*`, `check_dst_from_env`, `questions_from_env` |
| `vlm_live.rs` | `#[ignore]`: `vlm_mock_live`, `gpu_live_granite`, `gpu_live_sleep` (WP11.2, `MODEL_GATE=vllm-sleep`), `cpu_live_granite` |
| `svg_live.rs` | `#[ignore]`: `svg_mock_live`, `gpu_live_svg` |
| `watch_live.rs` | `#[ignore]`: `watch_mock_live` (tjänsten `itest-watch`) |
| `common/` | skal kring `evaluate::questions` |

Hur de körs: [docs/utveckling/bygg-och-test.md](../../../docs/utveckling/bygg-och-test.md) och [docs/utveckling/integrationstester.md](../../../docs/utveckling/integrationstester.md).
