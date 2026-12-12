# 0108 Compose-profiler för CPU-modeller och remote

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Beslut WP10 (underlag `docs/steg0-cpu-runners.md`); tidigare i `AGENTS.md`.

## Beslut

**Compose-profiler:** `cpu-vlm` (`docling` + `granite-cpu` med alias `granite-vlm` + `docmirror-cpu-vlm`, SVG av), `cpu-svg` (`svg-cpu` med alias `svg-worker` + `docmirror-cpu-svg`, VLM av; `svg.timeout_secs` = `CPU_SVG_TIMEOUT_SECS`, standard 7200), `cpu-vlm-vllm` (`granite-cpu-vllm`: `vllm/vllm-openai-cpu:v0.35.0-x86_64@sha256:5af55dea…`, `--model-impl transformers --enforce-eager`, `VLLM_CPU_KVCACHE_SPACE=2`; 7–8 GiB RAM, så på 16 GB inte tillsammans med `cpu-svg`) och `remote` (`docmirror-remote` + `docling-remote` på nätverken `backend` och `remote`; `backend` förblir internt). `mem_limit` per modelltjänst (`GRANITE_CPU_MEM_LIMIT` 3g, `GRANITE_VLLM_MEM_LIMIT` 10g, `SVG_CPU_MEM_LIMIT` 14g). Giltiga kombinationer står i huvudet i `compose.yaml`: en av `gpu`, `cpu`, `cpu-vlm`, `cpu-vlm-vllm`, `mock`, `docling-py`, `remote`; `cpu-svg` ensam eller med `cpu-vlm`/`cpu-vlm-vllm` (då `-e DOCMIRROR_NO_SVG=false`); `dev` med vilken som helst. Alla tio profiler och de två kombinationerna klarar `config -q` (release-kontrollens steg b).

## Motivering

Se beslutet ovan.

## Konsekvenser

Se [docs/drift/profiler.md](../drift/profiler.md).
