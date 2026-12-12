# 0062 Frågekontrollen som testhjälp

- **Datum:** 2026-12-10
- **Status:** Ersatt av [0079](0079-sok-och-sparbarhetstest.md)
- **Källa:** Implementationsval i WP6; tidigare i `AGENTS.md`.

## Beslut

**Testhjälp:** frågekontrollen ligger i `crates/docmirror/tests/common/mod.rs` och används av `docling_live_corpus_questions` och det nya `questions_from_env` (e2e mot ett befintligt `DST`; WP8 formaliserar den).

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
