# Avbilder och låsningar

Syfte: alla avbilder med bas, tagg och digest. Fullständiga digests står i Dockerfilerna och `compose.yaml`; uppdatera dem där och här samtidigt.

| Avbild | Dockerfil / källa | Bas (tagg@digest) |
|---|---|---|
| `docmirror` (runtime, alla `docmirror*`-tjänster) | `docmirror.Dockerfile`, steget `runtime` | `FROM scratch`; byggs med `rust:1.100.1-alpine3.24@sha256:18f97694…` |
| `docmirror-mock-openai` (`mock-granite`, `mock-svg`) | `docmirror.Dockerfile`, steget `mock-openai` | `FROM scratch` (1,3 MB) |
| `docling` | – | `ghcr.io/docling-project/docling-rs-serve:2.100.1@sha256:841d0052…` |
| `docling-py` | – | `quay.io/docling-project/docling-serve-cpu:v1.41.0@sha256:01150ae3…` |
| `granite-vlm`, `fetch-models` | – | `vllm/vllm-openai:v0.35.0@sha256:626d4b15…` |
| `svg-worker` | `svg-worker.Dockerfile` | `vllm/vllm-openai:v0.33.0@sha256:d825baf9…` + processorpatch |
| `granite-cpu` | `granite-cpu.Dockerfile` | `python:3.12-slim@sha256:5b5fe805…` |
| `svg-cpu` | `svg-cpu.Dockerfile` | `python:3.12-slim@sha256:5b5fe805…` |
| `granite-cpu-vllm` | – | `vllm/vllm-openai-cpu:v0.35.0-x86_64@sha256:5af55dea…` |
| `docmirror-fixtures` | `fixtures.Dockerfile` | `python:3.12-slim@sha256:5b5fe805…` |

Verktyg i bygget: `cargo-chef` 0.1.78, `cargo-about` 0.9.3, mål `x86_64-unknown-linux-musl`.

Beslut: separata vLLM-versioner [0007](../../docs/beslut/0007-separata-vllm-versioner.md), CPU-avbilderna [0107](../../docs/beslut/0107-cpu-modellservrar.md), `granite-cpu-vllm` [0108](../../docs/beslut/0108-compose-profiler-cpu-och-remote.md).
