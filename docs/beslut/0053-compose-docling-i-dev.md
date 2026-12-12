# 0053 docling i profilen dev för itest

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP5; tidigare i `AGENTS.md`.

## Beslut

**Compose:** `docling` har även profilen `dev` så att `itest` kan bero på den. `itest` ligger på `backend` (för `docling`) och `default` (crates.io); `backend` förblir internt.

## Motivering

`itest` behöver en riktig Docling.

## Konsekvenser

`backend` förblir internt.
