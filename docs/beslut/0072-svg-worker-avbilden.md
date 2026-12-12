# 0072 svg-worker-avbilden: patch vid build

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP7; tidigare i `AGENTS.md`.

## Beslut

**`svg-worker`-avbilden:** steget `patch` kör `docker/svg-worker/patch_deepseek_ocr.py` (README:ns kod; sökvägen via `find_spec`, jämförd med README:ns `sysconfig`-sökväg; varje regex måste träffa exakt en rad) och `verify_patch.py` (källtext, AST och import av modulen; fungerar utan GPU). Steget `runtime` är basavbilden plus bara den patchade filen (kontrolleras igen, bytekoden kompileras om), `serve.sh` som `ENTRYPOINT` (`vllm serve baidu/Unlimited-SVG --revision b6398465… --served-model-name Unlimited-SVG` med README:ns flaggor, `--host 0.0.0.0 --port 8000`, `--gpu-memory-utilization ${SVG_GPU_MEMORY_UTILIZATION:-0.55}`, extra argument sist) och miljön `VLLM_USE_V2_MODEL_RUNNER=0`, `TRITON_ALLOW_NON_CONSTEXPR_GLOBALS=1`, `HF_HOME=/models`, `HF_HUB_OFFLINE=1`, `LD_LIBRARY_PATH=/usr/local/lib/python3.12/dist-packages/nvidia/cudnn/lib:<basens värde>`. **Verifierat vid build:** basavbilden innehåller redan exakt `nvidia-cudnn-cu13 9.24.0.43` (och `torch 2.14.0+cu130`, `transformers 5.20.2`), så inget installeras; bygget avbryts om katalogen, `libcudnn.so.9` eller versionen avviker. Originalvärdena före patchen var `BASE_SIZE = 1024`, `IMAGE_SIZE = 640`, `CROP_MODE = True` (rad 21–23), som i Steg 0. Compose: `svg-worker` har ingen `command` längre, `SVG_GPU_MEMORY_UTILIZATION` från `.env`, samma hälsokontroll (`/health`).

## Motivering

Unlimited-SVG kräver processorpatchen; den görs bara här.

## Konsekvenser

Se [docker/docs/svg-worker.md](../../docker/docs/svg-worker.md).
