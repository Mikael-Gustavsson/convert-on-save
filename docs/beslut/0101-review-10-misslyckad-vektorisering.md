# 0101 Misslyckad vektorisering av befintligt raster

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Granskningsfixar (2026-12-11); regressionstester `review_10_*`; tidigare i `AGENTS.md`.

## Beslut

**Misslyckad vektorisering** av en bild som redan har ett raster (t.ex. från `--no-svg`) uppdaterar rasterposten till `vector_failed` med aktuella `svg_params` (`AssetLookup::replace`).

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
