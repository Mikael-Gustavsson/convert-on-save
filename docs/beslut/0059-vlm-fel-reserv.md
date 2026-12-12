# 0059 VLM-fel ger native-resultatet som partial

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP6; tidigare i `AGENTS.md`.

## Beslut

**VLM-fel:** bara ett VLM-resultat med status `ok`/`partial` ersätter native-resultatet. När alla sidor misslyckas i VLM-anropet (t.ex. 404 "model does not exist" från vLLM) svarar docling-rs **422** (`parse error: vlm: … (all N pages failed)`), vilket annars hade blivit `unsupported`. Både det och fel/`failed` ger native-resultatet med status `partial` och orsaken `VLM-vägen misslyckades: …`.

## Motivering

docling-rs svarar 422 när alla sidor misslyckas.

## Konsekvenser

Se beslutet ovan.
