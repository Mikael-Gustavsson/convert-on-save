# 0054 Modellval: --model och GRANITE_MODEL

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP6; tidigare i `AGENTS.md`.

## Beslut

**Modellval:** `--model 500m|2b` / `vlm.model` / `DOCMIRROR_VLM_MODEL`. I compose följer allt `GRANITE_MODEL=500m|2b` (ersätter de tidigare `GRANITE_MODEL=<repo>`, `GRANITE_REVISION`, `GRANITE_EXTRA_BODY`). `granite-vlm` startas av ett `sh -c`-skript som väljer repo, låst revision och flaggor: 500m får `--gpu-memory-utilization` (`GRANITE_GPU_MEMORY_UTILIZATION`, standard 0,30) och `--trust-request-mm-kwargs`; 2b får ingen av dem (som modellkortet), utom `--gpu-memory-utilization` när variabeln är satt. `--served-model-name` = repo-id:t. `docling` startas också via skript: `DOCLING_RS_VLM_MODEL` = repo-id:t, och `DOCLING_RS_VLM_EXTRA_BODY` (fine_route) bara för 500m med `GRANITE_FINE_ROUTE=true`. Skriptet för `granite-vlm` är provkört med en låtsas-`vllm` för 500m/2b/ogiltigt värde, inte på GPU.

## Motivering

Ett ställe styr repo, revision och flaggor.

## Konsekvenser

Se beslutet ovan.
