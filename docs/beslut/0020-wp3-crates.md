# 0020 Nya crates i WP3

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP3; tidigare i `AGENTS.md`.

## Beslut

**Nya crates:** `unicode-normalization` (NFC), `getrandom` 0.4 (CSPRNG för id:n och temporärfilnamn; samma version som `tempfile` drar in), `sha2` 0.11 (`md_sha256` vid avstämning, senare källfiler och bilder), `serde_json` (JSONL). `tempfile` bara som dev-beroende. Ingen `url`/`percent-encoding`: kodningen är ett tjugotal rader och reglerna nedan är egna.

## Motivering

Se respektive crate i texten.

## Konsekvenser

Se [crates/docmirror/docs/crates.md](../../crates/docmirror/docs/crates.md).
