# 0007 Separata vLLM-versioner för granite-vlm och svg-worker

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Steg 0 (`docs/steg0-*.md`); tidigare i `AGENTS.md`.

## Beslut

**Separata vLLM-versioner:** `granite-vlm` kör `vllm/vllm-openai:v0.35.0` (första release med Granite Docling; v0.33.0 saknar stödet), `svg-worker` kör `v0.33.0` som Unlimited-SVG låser. Två avbilder på cirka 10 GB vardera.

## Motivering

v0.33.0 saknar Granite Docling; Unlimited-SVG låser v0.33.0.

## Konsekvenser

Två avbilder på cirka 10 GB vardera.
