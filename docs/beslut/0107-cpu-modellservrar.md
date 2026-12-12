# 0107 Modellservrar på CPU som egna avbilder

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Beslut WP10 (underlag `docs/steg0-cpu-runners.md`); tidigare i `AGENTS.md`.

## Beslut

**Modellservrar på CPU är egna avbilder** (`docker/granite-cpu.Dockerfile`, `docker/svg-cpu.Dockerfile`, bygg-kontext `docker/`). Flerstegsbygge på `python:3.12-slim@sha256:5b5fe805…` (deps → test → runtime), låsta hjul (`docker/cpu-server/requirements-*.txt`, torch från PyTorch:s CPU-index), venv i `/opt/venv`, `USER 65532:65532`, `HF_HOME=/models`, `HF_HUB_OFFLINE=1`, skrivskyddat rotfilsystem med tmpfs `/tmp`, vikterna från volymen `models` (skrivskyddad). Gemensam server i standardbiblioteket (`openai_compat.py`): `/health`, `/v1/models`, `/v1/chat/completions` (icke-strömmande), ett anrop i taget, `MODEL_IDLE_UNLOAD_SECS` (0 = aldrig) släpper modellen efter tomgång, `malloc_trim` efter laddning och avlastning, valfri `API_KEY` (Bearer). Ingen paketpatch.

- `granite-cpu`: transformers 5.23.0, torch 2.14.0+cpu, `GRANITE_MODEL=500m|2b` (låsta revisioner), serverat modellnamn = repo-id, bf16. Tolkar docling-rs fält (`mm_processor_kwargs.fine_route`, `stop`, `max_tokens`, `temperature`).
- `svg-cpu`: transformers 4.46.3, torch 2.6.0+cpu, `Unlimited-SVG` med `custom_code`; `.cuda()` görs till identitet i processen (inte i filerna), `infer`-parametrarna som i `svg-worker` (2048/2048, `crop_mode=False`). `MAX_TOKENS_CAP` (30000).
- pytest körs i steget `--target test` (`docker build -f docker/granite-cpu.Dockerfile --target test docker`, 24 + 24 tester). GPU-tjänsten `svg-worker` är oförändrad.
- `fetch-models` kör `chmod -R a+rX /models` efter nedladdningen (HF-filer kan ha läge 600, och CPU-tjänsterna kör som 65532).

## Motivering

Se beslutet ovan.

## Konsekvenser

Se [docker/cpu-server/AGENTS.md](../../docker/cpu-server/AGENTS.md).
