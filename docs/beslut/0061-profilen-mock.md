# 0061 Profilen mock

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP6; tidigare i `AGENTS.md`.

## Beslut

**Profilen `mock`:** `docling` (samma tjänst, även profilen `mock`), `mock-granite`/`mock-svg` med nätverksalias `granite-vlm`/`svg-worker` (inga ändrade URL:er i konfigurationen), `docmirror-mock` (VLM och SVG påslagna) och `itest-mock`. SVG-vägen används inte förrän i WP7; `mock-svg` startas redan nu.

## Motivering

VLM- och SVG-vägen ska kunna provas utan GPU.

## Konsekvenser

Se beslutet ovan.
