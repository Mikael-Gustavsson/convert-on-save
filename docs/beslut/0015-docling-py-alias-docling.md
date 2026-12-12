# 0015 docling-py under nätverksaliaset docling

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP1; tidigare i `AGENTS.md`.

## Beslut

**`docling-py`** nås under nätverksaliaset `docling`, så samma `docling.url` fungerar för båda backends. Profilerna `gpu`/`cpu` och `docling-py` ska inte kombineras.

## Motivering

Samma `docling.url` för båda backends.

## Konsekvenser

`gpu`/`cpu` och `docling-py` kombineras inte.
