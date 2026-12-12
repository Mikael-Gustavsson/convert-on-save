# 0051 VLM-vägen via Docling

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP5; tidigare i `AGENTS.md`.

## Beslut

**VLM:** samma klient med `pipeline=vlm` (`rs`) respektive `pipeline=vlm` och serverns standardpreset (`py`). Med `--no-vlm` är VLM-vägen en `UnsupportedConverter` (routern väljer den då aldrig). Tröskeln för omroutning är konfigurerbar: `vlm.min_chars_per_page = 50` (ny nyckel).

## Motivering

Samma klient för native och VLM.

## Konsekvenser

Se beslutet ovan.
