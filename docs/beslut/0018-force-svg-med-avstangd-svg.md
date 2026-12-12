# 0018 --force-svg med avstängd SVG ger fel vid körning

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP1; tidigare i `AGENTS.md`.

## Beslut

**`--force-svg` tillsammans med avstängd SVG** ger fel vid körning (inte i `clap`), eftersom `DOCMIRROR_NO_SVG=false` annars räknas som angiven.

## Motivering

`DOCMIRROR_NO_SVG=false` räknas annars som angiven i `clap`.

## Konsekvenser

Se beslutet ovan.
