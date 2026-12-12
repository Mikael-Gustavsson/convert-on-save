# Compose profiles and services

Purpose: which services `compose.yaml` has, which profile starts what and which profiles may be combined.

## Services

| Service | Responsibility | Image | GPU |
|---|---|---|---|
| `docmirror` (`-cpu`, `-py`) | Crawl, routing, hashing, HTTP calls, SVG validation, writing, index, journal, logs, evaluation | Own, Rust, static musl binary, `FROM scratch`, `USER 65532:65532` | No |
| `docling` | Document conversion (native and VLM route), image extraction, image classification, OCR | `ghcr.io/docling-project/docling-rs-serve:2.100.1@sha256:841d0052…` | No (CPU image) |
| `docling-py` | Alternative backend (profile `docling-py`) | `quay.io/docling-project/docling-serve-cpu:v1.41.0@sha256:01150ae3…` | No |
| `granite-vlm` | Granite Docling V2 behind an OpenAI-compatible API | `vllm/vllm-openai:v0.35.0@sha256:626d4b15…` | Yes |
| `svg-worker` | Unlimited-SVG behind an OpenAI-compatible API | Own, `docker/svg-worker.Dockerfile` on `vllm/vllm-openai:v0.33.0@sha256:d825baf9…` + processor patch at build | Yes |
| `fetch-models` | One-off job: downloads locked model revisions to the `models` volume | `vllm/vllm-openai:v0.35.0` | No |
| `mock-granite`, `mock-svg` | The `mock` profile: OpenAI-compatible mocks of `granite-vlm`/`svg-worker` (network aliases with the same names) | Own, `crates/mock-openai`, `FROM scratch` (the `mock-openai` stage in `docker/docmirror.Dockerfile`, 1.3 MB) | No |
| `granite-cpu` | The `cpu-vlm` profile: Granite Docling V2 on CPU (transformers 5.23.0), network alias `granite-vlm` | Own, `docker/granite-cpu.Dockerfile` on `python:3.12-slim@sha256:5b5fe805…`, `USER 65532:65532`, read-only | No |
| `granite-cpu-vllm` | The `cpu-vlm-vllm` profile: Granite in vLLM's CPU image, alias `granite-vlm` | `vllm/vllm-openai-cpu:v0.35.0-x86_64@sha256:5af55dea…` | No |
| `svg-cpu` | The `cpu-svg` profile: Unlimited-SVG on CPU (transformers 4.46.3), alias `svg-worker` | Own, `docker/svg-cpu.Dockerfile` (like `granite-cpu`) | No |
| `docmirror-cpu-vlm`, `docmirror-cpu-svg`, `docmirror-remote`, `docling-remote` | docmirror and docling for the profiles `cpu-vlm`/`cpu-vlm-vllm`, `cpu-svg` and `remote` (WP10) | Like `docmirror` and `docling` respectively | No |
| `docmirror-watch`, `-watch-cpu`, `-watch-cpu-vlm`, `-watch-mock` | `docmirror watch /src /dst` as a long-lived service (`restart: unless-stopped`, healthcheck `healthcheck --watch`) in the profiles `gpu`, `cpu`, `cpu-vlm`/`cpu-vlm-vllm`, `mock` (WP11) | Like `docmirror` | No |
| `docmirror-watch-live`, `itest-watch` | The `mock` profile: live watch test (SRC on a named volume, DST on a tmpfs volume owned by 65532) | `docmirror` and the toolchain respectively | No |

`GRANITE_MODEL=500m|2b` (default `500m`) controls `granite-vlm` (repo, locked revision, flags in a start script), `docling` (`DOCLING_RS_VLM_MODEL`, fine route) and `docmirror` (`DOCMIRROR_VLM_MODEL` = `--model`).

`MODEL_GATE=none|vllm-sleep` (default `none`, profiles `gpu` and `mock`, WP11.2) starts `granite-vlm` and `svg-worker` with vLLM's sleep mode (`--enable-sleep-mode`, `VLLM_SERVER_DEV_MODE=1`) and sets `DOCMIRROR_MODEL_GATE`, so that `docmirror` wakes them before work and puts them to sleep after idling ([0120](../beslut/0120-modellgrind-vllm-somn.md)). The mocks always have the sleep API.

Networks: `backend` is `internal: true` (no outgoing traffic); `egress` is used only by `fetch-models`, and `remote` only by `docmirror-remote`/`docling-remote` (the `remote` profile). Volumes: `models` (weights, shared by the GPU services, which run with `HF_HUB_OFFLINE=1`), `state` (journal, logs, reports, cache), plus bind mounts `/src:ro` and `/dst`.

## Profiles

| Profile | Contents |
|---|---|
| `gpu` | `docmirror` + `docling` + `granite-vlm` + `svg-worker` (full run) |
| `cpu` | `docmirror-cpu` + `docling` on CPU; no VLM, no SVG (implicit) |
| `docling-py` | `docmirror-py` + `docling-py` (Python docling-serve instead of the Rust port) |
| `fetch-models` | one-off job that downloads model weights to the `models` volume |
| `dev` | `fmt`, `lint`, `test`, `itest`, `fixtures` (the toolchain in a container, source code bind-mounted; `itest` starts `docling`) |
| `mock` | `docmirror-mock` + `docling` + `mock-granite` + `mock-svg`, `itest-mock`, `docmirror-watch-mock`, `docmirror-watch-live`, `itest-watch` |
| `cpu-vlm` | `docmirror-cpu-vlm` + `docling` + `granite-cpu` (alias `granite-vlm`), SVG off |
| `cpu-svg` | `svg-cpu` (alias `svg-worker`) + `docmirror-cpu-svg`, VLM off |
| `cpu-vlm-vllm` | like `cpu-vlm` but `granite-cpu-vllm` (7–8 GiB RAM) |
| `remote` | `docmirror-remote` + `docling-remote` against remote engines (`REMOTE_VLM_URL`, `REMOTE_SVG_URL`, API keys from the environment); the `remote` network has outgoing traffic |

## Valid combinations

- One of `gpu`, `cpu`, `cpu-vlm`, `cpu-vlm-vllm`, `mock`, `docling-py`, `remote`.
- `cpu-svg` alone or with `cpu-vlm`/`cpu-vlm-vllm`; then run `docmirror-cpu-vlm` with `-e DOCMIRROR_NO_SVG=false`.
- `dev` with any of them. Do not combine `mock` with `gpu`, nor `gpu`/`cpu` with `docling-py`.
- On 16 GB RAM, not `cpu-vlm-vllm` together with `cpu-svg`.
- All profiles and the two combinations must pass `docker compose --profile <p> config -q` (step b of the release check). The header of `compose.yaml` has the same list.

## Decisions

One service per profile [0014](../beslut/0014-en-docmirror-tjanst-per-profil.md), `docling-py` as `docling` [0015](../beslut/0015-docling-py-alias-docling.md), invalid default paths [0016](../beslut/0016-src-dst-ogiltigt-standardvarde.md), `docling` in `dev` [0053](../beslut/0053-compose-docling-i-dev.md), the `mock` profile [0061](../beslut/0061-profilen-mock.md), CPU and remote profiles [0108](../beslut/0108-compose-profiler-cpu-och-remote.md), `GRANITE_MODEL` [0054](../beslut/0054-modellval-granite-model.md), the watch services [0117](../beslut/0117-watch-drift.md), the images [docker/docs/avbilder.md](../../docker/docs/avbilder.md).

## The models on CPU: measured times

Granite Docling V2 and Unlimited-SVG run on CPU in their own small images (`granite-cpu`, `svg-cpu`: Python with locked CPU wheels, user 65532, read-only file system, weights from the `models` volume). Measured with Docker Desktop (8 vCPU, 15 GiB, no GPU):

| What | Time | RAM |
|---|---|---|
| Granite 500M (`granite-cpu`), loading | 8 s | 0.75 GiB |
| Granite 500M, light page (scanned contract) | 13–17 s per page | 0.75 GiB |
| Granite 500M, dense page | about 130 s | 0.75 GiB |
| `skannat-avtal.pdf` (2 pages), all the way through docling | 33 s | |
| Unlimited-SVG (`svg-cpu`), loading | 43–46 s | peak about 13 GiB, then 2.3 GiB |
| Unlimited-SVG, simple org chart (640 tokens) | 100 s (6–7 tokens/s) | about 5 GiB |
| Unlimited-SVG, complex diagram (5–15k tokens) | 15–80 min | |

Granite on CPU is thus good enough for scanned documents. SVG on CPU suits a few diagrams and a long timeout (`CPU_SVG_TIMEOUT_SECS`, default 7200 s). Recommended timeouts: `DOCLING_VLM_TIMEOUT=600` for 500M and 1200 for 2B (`GRANITE_MODEL=2b`, `GRANITE_CPU_MEM_LIMIT=8g`). `GRANITE_IDLE_UNLOAD_SECS`/`SVG_IDLE_UNLOAD_SECS` release the model from memory after idling. Evaluation: [reports/eval-2026-12-11-cpu-vlm.md](../../reports/eval-2026-12-11-cpu-vlm.md).

## Remote engines

The `remote` profile sends the VLM and SVG calls to another machine (e.g. a GPU server with vLLM, or `granite-cpu`/`svg-cpu` with `API_KEY`) behind an OpenAI-compatible API. Set `REMOTE_VLM_URL`, `REMOTE_SVG_URL`, `REMOTE_VLM_API_KEY` and `REMOTE_SVG_API_KEY` in `.env`. The keys are sent as `Authorization: Bearer`, are read only from the environment (`DOCMIRROR_VLM_API_KEY`/`DOCMIRROR_SVG_API_KEY`) and are never logged. `https://` works out of the box for certificates from public CAs (Mozilla's roots are built in). If you have your own CA: mount the PEM file and set `SSL_CERT_FILE` (or `http.extra_ca_file` in `config.toml`). Only `docmirror-remote` and `docling-remote` reach the `remote` network. `backend` stays internal.

## The standalone stack

[`deploy/compose.yaml`](../../deploy/compose.yaml) is the user's file in the release ([0121](../beslut/0121-leverans-ghcr-och-fristaende-compose.md)): `docmirror` (`watch`) and `docling` without a profile, `granite-cpu` in the `vlm` profile, `svg-cpu` in the `svg` profile, `fetch-models` in the `fetch-models` profile. The images are pulled from ghcr.io; nothing is built. [`deploy/compose.gpu.yaml`](../../deploy/compose.gpu.yaml) is its GPU counterpart ([0123](../beslut/0123-gpu-compose-for-anvandare.md), [gpu.md](gpu.md)): the same `docmirror` and `docling`, `granite-gpu` (vLLM, alias `granite-vlm`) in the `vlm` profile, `svg-gpu` (built from the release tag through a git build context, alias `svg-worker`) in the `svg` profile, and `fetch-models` in the vLLM image. `remote`, `mock`, `docling-py` and `dev` exist only in the repo's `compose.yaml`. A change to `docling`, `docmirror` or the model services must be made in all three files.
