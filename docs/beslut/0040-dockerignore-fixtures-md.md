# 0040 .dockerignore släpper igenom fixtures-.md

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP4; tidigare i `AGENTS.md`.

## Beslut

**`.dockerignore`** undantar `!tests/fixtures/**/*.md`, eftersom korpusen har en `.md`-källfil som testerna i `--target test` behöver.

## Motivering

Korpusen har en `.md`-källfil som testerna behöver.

## Konsekvenser

Se beslutet ovan.
