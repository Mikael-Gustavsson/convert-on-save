# AGENTS.md – docker/cpu-server

Syfte: OpenAI-kompatibla modellservrar på CPU för Granite Docling V2 (`granite-cpu`) och Unlimited-SVG (`svg-cpu`), byggda av `docker/granite-cpu.Dockerfile` och `docker/svg-cpu.Dockerfile` (kontext `docker/`). Reglerna i [rotens AGENTS.md](../../AGENTS.md) och [docker/AGENTS.md](../AGENTS.md) gäller också.

## Filer

| Fil | Innehåll |
|---|---|
| `openai_compat.py` | gemensam server i standardbiblioteket: `/health`, `/v1/models`, `/v1/chat/completions` (icke-strömmande), ett anrop i taget |
| `granite_server.py` | Granite (transformers 5.23.0, torch 2.14.0+cpu, bf16), `GRANITE_MODEL` (`500m` eller `2b`), tolkar `mm_processor_kwargs.fine_route`, `stop`, `max_tokens`, `temperature` |
| `svg_server.py` | Unlimited-SVG (transformers 4.46.3, torch 2.6.0+cpu, `custom_code`), `infer` som `svg-worker` (2048/2048, `crop_mode=False`) |
| `requirements-*.txt` | låsta hjul; torch från PyTorch:s CPU-index |
| `tests/` | pytest (`test_openai_compat.py`, `test_servers.py`) |

## Regler

- **Ingen paketpatch.** `.cuda()` görs till identitet i processen, inte i filerna.
- Bara standardbiblioteket i servern (ingen webbramverk). Låsta versioner i `requirements-*.txt`.
- Körs som `USER 65532:65532`, skrivskyddat rotfilsystem med tmpfs `/tmp`, `HF_HOME=/models`, `HF_HUB_OFFLINE=1`, vikter ur volymen `models` (skrivskyddad).
- `malloc_trim` efter laddning och avlastning är nödvändig (annars OOM i `svg-cpu`).

## Miljö

`MODEL_IDLE_UNLOAD_SECS` (0 = aldrig), `API_KEY` (valfri Bearer), `GRANITE_MODEL`, `MAX_TOKENS_CAP` (30000, `svg-cpu`). Minnesgränser i compose: `GRANITE_CPU_MEM_LIMIT` 3g, `SVG_CPU_MEM_LIMIT` 14g.

## Uppgift → läs detta

| Uppgift | Läs |
|---|---|
| Testa | `docker build -f docker/granite-cpu.Dockerfile --target test docker` (och `svg-cpu`), 24 + 24 tester |
| Köra mot docmirror | [docs/drift/kommandon.md](../../docs/drift/kommandon.md) (profilerna `cpu-vlm`, `cpu-svg`) |
| Bakgrund och alla detaljer | [0107](../../docs/beslut/0107-cpu-modellservrar.md), `docs/steg0-cpu-runners.md` |
| Uppmätta tider och minne | [docs/resultat.md](../../docs/resultat.md) (WP10) |
