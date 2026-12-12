# 0093 Backslash och styrtecken i källnamn

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Granskningsfixar (2026-12-11); regressionstester `review_02_*`; tidigare i `AGENTS.md`.

## Beslut

**`\` och styrtecken i källnamn** blir U+FF3C respektive U+FFFD i målsökvägen (`paths::target_base`). `source_path`/`source_url` är exakta. En post som inte kan journalföras (`Index::check_doc`) är ett fel för den filen. Bara journal- och indexfel (`IndexError::is_fatal`) avbryter körningen.

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
