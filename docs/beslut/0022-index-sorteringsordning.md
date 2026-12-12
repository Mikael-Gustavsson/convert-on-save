# 0022 Sorteringsordning i _index.jsonl

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP3; tidigare i `AGENTS.md`.

## Beslut

**Sorteringsordning i `_index.jsonl`:** `meta`, `doc`, `asset` (som i specens exempel), inte alfabetisk typordning; inom typ på `key`. Fältet `type` står först på varje rad (serde internt taggad).

## Motivering

Som i specens exempel.

## Konsekvenser

Se beslutet ovan.
