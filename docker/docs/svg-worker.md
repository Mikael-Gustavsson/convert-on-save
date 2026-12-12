# `svg-worker`-avbilden

Syfte: hur Unlimited-SVG byggs och startas på GPU (`docker/svg-worker.Dockerfile`, `docker/svg-worker/`).

- Bas `vllm/vllm-openai:v0.33.0@sha256:d825baf9…` (Unlimited-SVG låser v0.33.0; [0007](../../docs/beslut/0007-separata-vllm-versioner.md)).
- Steget `patch` kör `patch_deepseek_ocr.py` (processorpatchen ur Unlimited-SVG:s README) och `verify_patch.py`; varje regex måste träffa exakt en rad. Det är det **enda** stället där ett paket patchas.
- Steget `runtime` är basavbilden plus den patchade filen och `serve.sh` som `ENTRYPOINT`. Bygget avbryts om cuDNN-versionen avviker från `nvidia-cudnn-cu13 9.24.0.43`.
- `--gpu-memory-utilization` styrs av `SVG_GPU_MEMORY_UTILIZATION` (standard 0,55, preliminärt; [0011](../../docs/beslut/0011-gpu-minne-preliminart.md)).
- Bara bygget går att prova utan GPU (basavbilden är cirka 10 GB):

```sh
docker build -f docker/svg-worker.Dockerfile -t docmirror-svg-worker:local docker
docker compose --profile gpu build svg-worker
```

Alla detaljer (miljö, flaggor, verifierade versioner): [0072](../../docs/beslut/0072-svg-worker-avbilden.md). Öppna frågor: [docs/oppna-fragor.md](../../docs/oppna-fragor.md). CPU-varianten: [docker/cpu-server/AGENTS.md](../cpu-server/AGENTS.md).

Med `MODEL_GATE=vllm-sleep` startar `serve.sh` vLLM med `--enable-sleep-mode` och `VLLM_SERVER_DEV_MODE=1` (sömn-API:t, WP11.2, [0120](../../docs/beslut/0120-modellgrind-vllm-somn.md)); standard `none` ändrar ingenting.
