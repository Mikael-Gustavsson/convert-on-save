# 0096 needs_retry vid transportfel

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Granskningsfixar (2026-12-11); regressionstester `review_05_*`; tidigare i `AGENTS.md`.

## Beslut

**`needs_retry`** sätts i `doc`-posten (serde-standard `false`, utelämnas då) vid transportfel: svg-worker eller granite-vlm nås inte, tidsgräns, eller 502–504 efter omförsöken. Det gäller `ConvertError::Unavailable` och `ProcessedImage::needs_retry`. Dokumentet blir `partial` och konverteras om varje körning tills det lyckas. Ett ogiltigt modellsvar blir `vector_failed` med `svg_params` och försöks inte igen med samma parametrar.

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
