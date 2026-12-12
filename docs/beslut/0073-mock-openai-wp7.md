# 0073 mock-openai i WP7: loggning och inspelning

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP7; tidigare i `AGENTS.md`.

## Beslut

**`mock-openai`:** loggraden har även `top_p`, `top_k`, `repetition_penalty` och bild-URL:ens prefix; `serve_recorded` samlar anropen in-process (tester av anropets form). `itest-mock` beror på `mock-svg` och kör `vlm_mock_live` och nya `svg_mock_live` (`MOCK_SVG` väljer förväntningar). Ny fixture `tests/fixtures/images/pptx-org-chart.png` (PPTX-bilden i `projektoversikt.json` är ersatt med 1×1).

## Motivering

Testerna ska kunna kontrollera anropens form.

## Konsekvenser

Se beslutet ovan.
