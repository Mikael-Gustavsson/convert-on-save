# 0055 vlm_model skickas per anrop

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP6; tidigare i `AGENTS.md`.

## Beslut

**`vlm_model` per anrop:** `docmirror` skickar `vlm_model=<repo-id>` med `pipeline=vlm` (backend `rs`). **Verifierat** mot docling-rs-serve 2.100.1: fungerar utan `--allow-url-fetch` (bara `vlm_endpoint` kräver det) och har företräde framför `DOCLING_RS_VLM_MODEL`. `py` skickar det inte (serverns preset väljer modell).

## Motivering

Verifierat mot docling-rs-serve 2.100.1.

## Konsekvenser

Se beslutet ovan.
