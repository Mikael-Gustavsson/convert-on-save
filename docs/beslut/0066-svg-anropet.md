# 0066 Anropet till svg-worker

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP7; tidigare i `AGENTS.md`.

## Beslut

**Anropet (`clients::svg`):** `POST {svg.url}/chat/completions`, innehåll `[image_url, text "<image> SVG:"]`, `temperature`, `top_p` 1, `max_tokens`, `top_k` 0 och `repetition_penalty` 1 på toppnivå. **Avvikelse:** `stream: false` (referensklienten strömmar bara för förloppsvisning). Samtidighet `svg.max_concurrency` (1). Med SVG påslagen kontrollerar `ImageProcessor::preflight` (ny metod, standard ingen kontroll) att `svg.model` serveras, före första skrivningen; fel avbryter med kod 1 som VLM-kontrollen.

## Motivering

Som referensklienten, utan strömning.

## Konsekvenser

Se beslutet ovan.
