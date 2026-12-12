# 0086 GPU-detektering i release-kontrollen

- **Datum:** 2026-12-10/11
- **Status:** Gällande
- **Källa:** Implementationsval i WP9; tidigare i `AGENTS.md`.

## Beslut

**GPU-detektering (`--gpu`):** Docker Desktop på Windows registrerar runtime `nvidia` även utan GPU, så `docker info` räcker inte; provet är `docker run --gpus all docmirror:release --version` (fallerar med "WSL environment detected but no adapters were found" här). Utan GPU rapporteras steget `skipped (no GPU)`. Med GPU krävs volymen `docmirror_models` (från `fetch-models`). Nytt ignorerat test `gpu_live_svg` (riktig `svg-worker` på organisationsschemat, VLM av).

## Motivering

`docker info` räcker inte på Docker Desktop.

## Konsekvenser

Se beslutet ovan.
