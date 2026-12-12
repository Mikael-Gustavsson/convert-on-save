# 0076 evaluate: kombinationer backend × modell

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP8; tidigare i `AGENTS.md`.

## Beslut

**Kombinationer:** backend × modell. En kombination använder `DST` och `state_dir` som de är; flera får `<DST>/<backend>-<modell>/` och journal i `<state_dir>/evaluate/<backend>-<modell>/`, och varje underkatalog är ett eget `DST` (invarianterna gäller per underkatalog, `<DST>` självt innehåller bara underkatalogerna). Compose-profilerna serverar en backend och en modell åt gången, så i praktiken jämförs 500M/2B och `rs`/`py` med en körning per profil/`GRANITE_MODEL` och samma `--report-dir` (andra rapporten samma dag får `eval-<datum>-<HHMMSS>.md`).

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
