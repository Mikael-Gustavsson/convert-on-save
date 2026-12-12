# Compose-profiler och tjänster

Syfte: vilka tjänster `compose.yaml` har, vilken profil som startar vad och vilka profiler som får kombineras.

## Tjänster

| Tjänst | Ansvar | Avbild | GPU |
|---|---|---|---|
| `docmirror` (`-cpu`, `-py`) | Crawl, routing, hashning, HTTP-anrop, SVG-validering, skrivning, index, journal, loggar, utvärdering | Egen, Rust, statisk musl-binär, `FROM scratch`, `USER 65532:65532` | Nej |
| `docling` | Dokumentkonvertering (native och VLM-väg), bildextraktion, bildklassificering, OCR | `ghcr.io/docling-project/docling-rs-serve:2.100.1@sha256:841d0052…` | Nej (CPU-avbild) |
| `docling-py` | Alternativ backend (profil `docling-py`) | `quay.io/docling-project/docling-serve-cpu:v1.41.0@sha256:01150ae3…` | Nej |
| `granite-vlm` | Granite Docling V2 bakom OpenAI-kompatibelt API | `vllm/vllm-openai:v0.35.0@sha256:626d4b15…` | Ja |
| `svg-worker` | Unlimited-SVG bakom OpenAI-kompatibelt API | Egen, `docker/svg-worker.Dockerfile` på `vllm/vllm-openai:v0.33.0@sha256:d825baf9…` + processor-patch vid build | Ja |
| `fetch-models` | Engångsjobb: laddar ner låsta modellrevisioner till volymen `models` | `vllm/vllm-openai:v0.35.0` | Nej |
| `mock-granite`, `mock-svg` | Profilen `mock`: OpenAI-kompatibla mockar av `granite-vlm`/`svg-worker` (nätverksalias med samma namn) | Egen, `crates/mock-openai`, `FROM scratch` (steget `mock-openai` i `docker/docmirror.Dockerfile`, 1,3 MB) | Nej |
| `granite-cpu` | Profilen `cpu-vlm`: Granite Docling V2 på CPU (transformers 5.23.0), nätverksalias `granite-vlm` | Egen, `docker/granite-cpu.Dockerfile` på `python:3.12-slim@sha256:5b5fe805…`, `USER 65532:65532`, skrivskyddad | Nej |
| `granite-cpu-vllm` | Profilen `cpu-vlm-vllm`: Granite i vLLM:s CPU-avbild, alias `granite-vlm` | `vllm/vllm-openai-cpu:v0.35.0-x86_64@sha256:5af55dea…` | Nej |
| `svg-cpu` | Profilen `cpu-svg`: Unlimited-SVG på CPU (transformers 4.46.3), alias `svg-worker` | Egen, `docker/svg-cpu.Dockerfile` (som `granite-cpu`) | Nej |
| `docmirror-cpu-vlm`, `docmirror-cpu-svg`, `docmirror-remote`, `docling-remote` | docmirror och docling för profilerna `cpu-vlm`/`cpu-vlm-vllm`, `cpu-svg` och `remote` (WP10) | Som `docmirror` respektive `docling` | Nej |
| `docmirror-watch`, `-watch-cpu`, `-watch-cpu-vlm`, `-watch-mock` | `docmirror watch /src /dst` som långlivad tjänst (`restart: unless-stopped`, hälsokontroll `healthcheck --watch`) i profilerna `gpu`, `cpu`, `cpu-vlm`/`cpu-vlm-vllm`, `mock` (WP11) | Som `docmirror` | Nej |
| `docmirror-watch-live`, `itest-watch` | Profilen `mock`: levande bevakningstest (SRC på namngiven volym, DST på tmpfs-volym ägd av 65532) | `docmirror` respektive verktygskedjan | Nej |

`GRANITE_MODEL=500m|2b` (standard `500m`) styr `granite-vlm` (repo, låst revision, flaggor i ett startskript), `docling` (`DOCLING_RS_VLM_MODEL`, fin väg) och `docmirror` (`DOCMIRROR_VLM_MODEL` = `--model`).

`MODEL_GATE=none|vllm-sleep` (standard `none`, profilerna `gpu` och `mock`, WP11.2) startar `granite-vlm` och `svg-worker` med vLLM:s sömnläge (`--enable-sleep-mode`, `VLLM_SERVER_DEV_MODE=1`) och sätter `DOCMIRROR_MODEL_GATE`, så att `docmirror` väcker dem före arbete och söver dem efter tomgång ([0120](../beslut/0120-modellgrind-vllm-somn.md)). Mockarna har alltid sömn-API:t.

Nätverk: `backend` är `internal: true` (ingen utgående trafik); `egress` används bara av `fetch-models` och `remote` bara av `docmirror-remote`/`docling-remote` (profilen `remote`). Volymer: `models` (vikter, delas av GPU-tjänsterna, som körs med `HF_HUB_OFFLINE=1`), `state` (journal, loggar, rapporter, cache), samt bind-monteringar `/src:ro` och `/dst`.

## Profiler

| Profil | Innehåll |
|---|---|
| `gpu` | `docmirror` + `docling` + `granite-vlm` + `svg-worker` (full körning) |
| `cpu` | `docmirror-cpu` + `docling` på CPU; ingen VLM, ingen SVG (implicit) |
| `docling-py` | `docmirror-py` + `docling-py` (Python-docling-serve i stället för Rust-porten) |
| `fetch-models` | engångsjobb som laddar ner modellvikter till volymen `models` |
| `dev` | `fmt`, `lint`, `test`, `itest`, `fixtures` (verktygskedjan i container, källkoden bind-monterad; `itest` startar `docling`) |
| `mock` | `docmirror-mock` + `docling` + `mock-granite` + `mock-svg`, `itest-mock`, `docmirror-watch-mock`, `docmirror-watch-live`, `itest-watch` |
| `cpu-vlm` | `docmirror-cpu-vlm` + `docling` + `granite-cpu` (alias `granite-vlm`), SVG av |
| `cpu-svg` | `svg-cpu` (alias `svg-worker`) + `docmirror-cpu-svg`, VLM av |
| `cpu-vlm-vllm` | som `cpu-vlm` men `granite-cpu-vllm` (7–8 GiB RAM) |
| `remote` | `docmirror-remote` + `docling-remote` mot fjärrmotorer (`REMOTE_VLM_URL`, `REMOTE_SVG_URL`, API-nycklar ur miljön); nätverket `remote` har utgående trafik |

## Giltiga kombinationer

- En av `gpu`, `cpu`, `cpu-vlm`, `cpu-vlm-vllm`, `mock`, `docling-py`, `remote`.
- `cpu-svg` ensam eller med `cpu-vlm`/`cpu-vlm-vllm`; kör då `docmirror-cpu-vlm` med `-e DOCMIRROR_NO_SVG=false`.
- `dev` med vilken som helst. Kombinera inte `mock` med `gpu`, och inte `gpu`/`cpu` med `docling-py`.
- På 16 GB RAM inte `cpu-vlm-vllm` tillsammans med `cpu-svg`.
- Alla profiler och de två kombinationerna ska klara `docker compose --profile <p> config -q` (release-kontrollens steg b). Huvudet i `compose.yaml` har samma lista.

## Beslut

En tjänst per profil [0014](../beslut/0014-en-docmirror-tjanst-per-profil.md), `docling-py` som `docling` [0015](../beslut/0015-docling-py-alias-docling.md), ogiltiga standardsökvägar [0016](../beslut/0016-src-dst-ogiltigt-standardvarde.md), `docling` i `dev` [0053](../beslut/0053-compose-docling-i-dev.md), profilen `mock` [0061](../beslut/0061-profilen-mock.md), CPU- och fjärrprofiler [0108](../beslut/0108-compose-profiler-cpu-och-remote.md), `GRANITE_MODEL` [0054](../beslut/0054-modellval-granite-model.md), bevakningstjänsterna [0117](../beslut/0117-watch-drift.md), avbilderna [docker/docs/avbilder.md](../../docker/docs/avbilder.md).
