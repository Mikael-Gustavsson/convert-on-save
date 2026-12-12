# Architecture

Overview of docmirror's subsystems with one diagram per subsystem. The diagrams show components,
how they interact, which interfaces are exposed and which models and external
components are used. Details and decisions are in [AGENTS.md](../AGENTS.md) (with further links), [beslut/](beslut/README.md),
[specifikation.md](../specifikation.md) and the verified facts in
[steg0-docling-rs.md](steg0-docling-rs.md) and [steg0-modeller.md](steg0-modeller.md).

The diagrams are hand-written SVG files in [diagrams/](diagrams/). The colours mean the same in
all diagrams: blue is our own code or our own image, green is third-party images used
as is, yellow is volumes and data, dashed purple is hosts and external interfaces, and
a red GPU label means the service requires an NVIDIA GPU.

- [System overview](#system-overview)
- [docmirror](#docmirror)
- [docling](#docling)
- [granite-vlm](#granite-vlm)
- [svg-worker](#svg-worker)
- [The models on CPU and remote engines](#the-models-on-cpu-and-remote-engines)
- [The output contract](#the-output-contract)
- [Build, test and release](#build-test-and-release)
- [Compose profiles](#compose-profiles)

## System overview

![System overview: containers, networks, volumes and external interfaces](diagrams/oversikt.svg)

Everything runs in containers via [`compose.yaml`](../compose.yaml). `docmirror` is the
only component of our own in the run flow; it speaks only HTTP and all ML lives in separate containers.

| Component | Role | Image |
|---|---|---|
| `docmirror` | Orchestrates: crawl, routing, HTTP calls, image flow, writing, index, journal | Own, `FROM scratch` |
| `docling` | Document conversion, OCR, image classification, the VLM path | `docling-rs-serve:2.100.1` |
| `granite-vlm` | Granite Docling V2 for scanned pages | `vllm/vllm-openai:v0.35.0` |
| `svg-worker` | Unlimited-SVG, redraws diagrams as SVG | Own, on `vllm/vllm-openai:v0.33.0` |
| `fetch-models` | One-off job that downloads the weights | `vllm/vllm-openai:v0.35.0` |

**External interfaces:** the source tree is mounted read-only at `/src`, the destination tree at `/dst`,
journal and logs in the volume `state` (`/state`), the configuration at `/config/config.toml`
(`:ro`). No service publishes ports on the host; everything goes over the internal network
`backend`. Only `fetch-models` reaches the internet (the network `egress`), and only to fetch
pinned model revisions from Hugging Face into the volume `models`. The consumer is an LLM or
a human searching `DST` with `rg`, `grep`, `find` and `cat`.

**Placement of the model services.** `docling` and `docmirror` see `granite-vlm` and
`svg-worker` only as OpenAI-compatible endpoints (`DOCLING_RS_VLM_ENDPOINT`, `vlm.url`,
`svg.url`). They can therefore run locally on GPU (the profile `gpu`), locally on CPU, on a
remote host, or be replaced by mocks (the profile `mock`). `compose.yaml` currently defines only
the GPU variant and the mocks; a remote host additionally requires the network to let the
traffic through, since `backend` is internal.

More: [drift/profiler.md](drift/profiler.md),
[specifikation.md, Arkitektur](../specifikation.md#arkitektur).

## docmirror

![docmirror: modules and data flow](diagrams/docmirror.svg)

A statically linked Rust binary (`x86_64-unknown-linux-musl`) in an empty image
(`FROM scratch`, about 16 MB, `USER 65532:65532`, `read_only`). All logic lives in
the library `crates/docmirror`; `main.rs` is a thin shell.

**The flow** (`pipeline::convert`): the index and the journal are opened and reconciled against `DST`,
`crawler` lists the source files, each file is judged unchanged (size, mtime, SHA-256)
or to be converted, `router` picks `native`, `vlm` or `unsupported`,
`converters` calls Docling and yields the intermediate model `ConvertedDocument`, `images`
handles the images, `writer` writes `.md` atomically and `index` journals the entries and
writes `_index.jsonl` at checkpoints. `text` normalizes the text.

**Interfaces:**

- CLI: `convert`, `evaluate`, `check`, `watch`, `healthcheck [--watch]` (exit code 0, 1, 2
  or 130).
- Files: `/src` is read, `/dst` and `/state` are written, `/config/config.toml` is read.
- HTTP clients (`clients::http`: reqwest with rustls, timeout, backoff, semaphore per
  service): `clients::docling` against `docling:5001`, `clients::openai` against
  `granite-vlm:8000/v1/models` (model check), `clients::svg` against
  `svg-worker:8000/v1/chat/completions`.
- Logs: JSON on stdout and `<state>/logs/run-<tid>.jsonl` (`watch`: one file per day,
  `watch-<datum>.jsonl`).

**Watching** (`watch`, WP11): a long-lived loop around the same pass
(`pipeline::run_until`). The module `watch` has a pure scheduler (`watch::scheduler`:
poll timer from the end of the previous pass, debounce for events, at most one pending pass,
deferred files, nightly full reconciliation), an inotify source in its own thread
(`watch::events`, signal only, never truth), the file system type from
`/proc/self/mountinfo` (`watch::mountinfo`: inotify only on local Linux file systems),
POSIX time zones without a time zone database (`watch::tz`) and the status file
`/state/watch-status.json` (`watch::status`, read by `healthcheck --watch`). The pipeline
got three optional modes for this: `min_age` (settle: young files are deferred and keep
their output), `verify_hashes` (full reconciliation) and `delete_guard` (guard against
mass deletion). Background and measurements: [utredning-bevakning.md](utredning-bevakning.md).

More: [crates/docmirror/docs/moduler.md](../crates/docmirror/docs/moduler.md),
[utveckling/bygg-och-test.md](utveckling/bygg-och-test.md).

## docling

![docling: endpoints, pipelines and models](diagrams/docling.svg)

`docling` is the third-party image `ghcr.io/docling-project/docling-rs-serve:2.100.1`
(pinned digest), the Rust port of Docling. It runs on CPU as user 10001 with a
read-only root file system and answers on port 5001 on the network `backend`.

**Endpoints:** `POST /v1/convert` (own route, raw DoclingDocument JSON, used by
docmirror), `POST /v1/convert/file` (compatible with Python `docling-serve`),
`GET /ready` (503 until warm-up is done; the compose healthcheck) and `GET /health`.

**The call from docmirror** is multipart with `file`, `to=json`, `images=embedded`,
`do_picture_classification`, `do_picture_ocr`, `ocr_engine=tesseract`, `ocr_lang=swe`
and `document_timeout`; on the VLM path additionally `pipeline=vlm` and `vlm_model`.

**Models in the image:** layout model (RT-DETR, ONNX), TableFormer for tables,
Tesseract 5.5.3 with `swe` (the built-in PP-OCR only handles `en` and `ch`) and
DocumentFigureClassifier v2.5 (26 classes) for image classification. On the VLM path each
page is rendered as PNG and sent to `granite-vlm`; the response (DocLang) becomes a DoclingDocument.

**Alternative:** the profile `docling-py` runs Python `docling-serve`
(`quay.io/docling-project/docling-serve-cpu:v1.41.0`) under the same network name; docmirror
then calls `POST /v1/convert/file` and checks `GET /health`.

More: [steg0-docling-rs.md](steg0-docling-rs.md),
[steg0-modeller.md sections 3 and 4](steg0-modeller.md).

## granite-vlm

![granite-vlm: Granite Docling V2 in vLLM](diagrams/granite-vlm.svg)

`granite-vlm` runs Granite Docling V2 in `vllm/vllm-openai:v0.35.0` (the first version with
support) behind an OpenAI-compatible API on port 8000. `GRANITE_MODEL` selects model and
pinned revision and must be the same for `granite-vlm`, `docling` and `docmirror`:

| `GRANITE_MODEL` | Model and revision | Notes |
|---|---|---|
| `500m` (default) | `ibm-granite/granite-docling-v2-500m@5c755096c2bda47ca448794fb842f758dd959a58` | `--gpu-memory-utilization 0.30`, `--trust-request-mm-kwargs`, fine route (`fine_route`) for all pages |
| `2b` | `ibm-granite/granite-docling-v2-2b@1188de9c73d1944d15bbd03ea8691fffe9d1ac09` | no fine route; vLLM's default for GPU memory unless `GRANITE_GPU_MEMORY_UTILIZATION` is set |

**Endpoints:** `GET /v1/models` (docmirror's model check), `POST /v1/chat/completions`
(the calls from docling) and `GET /health` (healthcheck).

**The call:** docling sends one page at a time with the prompt `<doclang>` (text first, then
the page image), `temperature: 0`, `skip_special_tokens: false` and stop at `</doclang>`.
`--served-model-name` is the repo id; the name `granite-docling-v2` is what makes docling
pick that prompt. The response is DocLang (XML with `<loc_N>` coordinates and OTSL tables),
which docling turns into a DoclingDocument and docmirror into Markdown with `page=` markers.

The weights are read from the volume `models` with `HF_HUB_OFFLINE=1`. Swedish is not in
the model card, so standalone images always go native with Tesseract.

More: [steg0-modeller.md section 2](steg0-modeller.md),
[oppna-fragor.md](oppna-fragor.md).

## svg-worker

![svg-worker: build, service and the image flow in docmirror](diagrams/svg-worker.svg)

`svg-worker` is our own thin image
([`docker/svg-worker.Dockerfile`](../docker/svg-worker.Dockerfile)) on
`vllm/vllm-openai:v0.33.0`, the version Unlimited-SVG pins. At build time
[`patch_deepseek_ocr.py`](../docker/svg-worker/patch_deepseek_ocr.py) changes three constants in
vLLM's `deepseek_ocr.py` (`BASE_SIZE = 2048`, `IMAGE_SIZE = 2048`, `CROP_MODE = False`)
and [`verify_patch.py`](../docker/svg-worker/verify_patch.py) checks the result.
The patch is applied only here, never at runtime.

The service runs `vllm serve baidu/Unlimited-SVG` at pinned revision
`b639846504cd82058351bd2db65da17c4a848b6c` as `Unlimited-SVG`, with `--max-num-seqs 1`
and the flags from the model's README ([`serve.sh`](../docker/svg-worker/serve.sh)).
Endpoints: `GET /v1/models`, `POST /v1/chat/completions`, `GET /health` on port 8000.

**In docmirror** (`images::vector::SvgProcessor`): images below `min_side_px` are skipped,
photos are saved as the original raster, and diagrams are deduplicated on the image's SHA-256 and
`svg_params`. The image is preprocessed as in Unlimited-SVG's client (EXIF, alpha onto white,
padded to 2048 × 2048 with grey 127) and sent with the text `<image> SVG:`,
`temperature: 0.0` and `max_tokens: 30000`. The response is validated (extraction of `<svg>`,
XML, root element, size). If it is rejected, a retry is made with temperature 0.3; if it is rejected
again, the original raster is saved with status `vector_failed` and the document becomes `partial`.

More: [steg0-modeller.md section 1](steg0-modeller.md),
[specifikation.md, Bilder](../specifikation.md#bilder-svg-eller-originalraster).


## The models on CPU and remote engines

Without a GPU, `granite-vlm` and `svg-worker` are replaced by our own CPU services with the same
network names, so that `docling` and `docmirror` do not notice a difference:

| Service (profile) | Reached as | Image | Model | Measured (8 vCPU) |
|---|---|---|---|---|
| `granite-cpu` (`cpu-vlm`) | `granite-vlm` | Own, [`docker/granite-cpu.Dockerfile`](../docker/granite-cpu.Dockerfile): `python:3.12-slim`, torch 2.14.0+cpu, transformers 5.23.0 | Granite Docling V2 500M/2B, bf16 | 13–17 s per light page, 0.75 GiB |
| `granite-cpu-vllm` (`cpu-vlm-vllm`) | `granite-vlm` | `vllm/vllm-openai-cpu:v0.35.0-x86_64` (`--model-impl transformers --enforce-eager`) | same | 7–8 GiB RAM |
| `svg-cpu` (`cpu-svg`) | `svg-worker` | Own, [`docker/svg-cpu.Dockerfile`](../docker/svg-cpu.Dockerfile): torch 2.6.0+cpu, transformers 4.46.3 | Unlimited-SVG, bf16, 2048 × 2048 without cropping | 6–7 tokens/s, about 100 s for a simple diagram; peak 13 GiB at load |

Our own images share a small HTTP server in the standard library
([`docker/cpu-server/openai_compat.py`](../docker/cpu-server/openai_compat.py)):
`GET /health`, `GET /v1/models`, `POST /v1/chat/completions`, one call at a time, optional
`API_KEY` (Bearer) and `MODEL_IDLE_UNLOAD_SECS`, which releases the model after idling. They run
as 65532 with a read-only root file system and read the weights read-only from the volume `models`
(offline). pytest runs in the build stage `test`. Unlimited-SVG's model code calls `.cuda()`;
the server turns the call into identity in-process, without changing any packages.

**Page markers on the VLM path:** the docling-rs VLM path gives no provenance. docmirror
therefore sends a multi-page PDF one page at a time (`pages=N-N`) and sets `page=N` itself, regardless
of whether the model runs on GPU, CPU or a remote machine.

**Remote engines (the profile `remote`):** `docmirror-remote` and `docling-remote` reach another
machine over the network `remote` (`REMOTE_VLM_URL`, `REMOTE_SVG_URL`). The API keys
come only from the environment and are sent as Bearer. TLS uses rustls with Mozilla's built-in
roots, plus `SSL_CERT_FILE` or `http.extra_ca_file` for a custom CA. `backend` stays
internal.

More: [steg0-cpu-runners.md](steg0-cpu-runners.md),
[beslut/ (WP10)](beslut/README.md),
[profiler.md, The models on CPU](drift/profiler.md#the-models-on-cpu-measured-times).

## The output contract

![The output contract: the DST tree, one .md, _index.jsonl and traceability](diagrams/utdata.svg)

`DST` contains only `.md` files in a mirrored structure, image files under
`_assets/<first two characters of id>/<id>.<ext>` and `_index.jsonl`. Each `.md` has
front matter, a source line, location markers (`page=`, `slide=`, `sheet=`) and image links
followed by an image-text block. `_index.jsonl` has one entry per line of the types `meta`, `doc`
and `asset`; `doc.assets` points to the `asset` entries' keys and `asset.path` to the file.

A hit is traced like this: search with `rg`, take the nearest `docmirror:loc` marker above
the hit line as location and `source_url` from the front matter as source. The format is a public
interface and changes only with a raised `schema`.

More: [kontrakt/utdata.md](kontrakt/utdata.md),
[specifikation.md, Spårbarhet](../specifikation.md#spårbarhet-till-originalet).

## Build, test and release

![Build, test and release](diagrams/bygg-och-test.svg)

[`docker/docmirror.Dockerfile`](../docker/docmirror.Dockerfile) is a multi-stage build:
`toolchain` (Rust, rustfmt, clippy, cargo-chef), `planner` and `deps` (dependencies cached
separately), `builder` (static binary), `lint`, `test`, `about-tool` and `licenses`
(licence texts with cargo-about), `mock-openai` and the default stage `runtime`. The profile
`dev` runs the toolchain in the `toolchain` image with the source code bind-mounted.

The checks run in three layers: the pre-commit hook builds `lint` and `test`, CI builds
`lint`, `test` and `runtime` with a smoke test, and
[`scripts/release-check.sh`](../scripts/release-check.sh) runs steps a–k (git, compose,
build, integration tests, end-to-end in `cpu` and `mock`, optionally svg-worker, GPU, CPU models and watching, and the standalone user stack).
The release agent ([`.claude/agents/release.md`](../.claude/agents/release.md)) runs
the script and creates the tag and GitHub release only if everything is green. When the release is published,
[`release.yml`](../.github/workflows/release.yml) builds the images, publishes them on ghcr.io,
smoke-tests [`deploy/compose.yaml`](../deploy/compose.yaml) with them and uploads the user files
([0121](beslut/0121-leverans-ghcr-och-fristaende-compose.md)).

More: [utveckling/bygg-och-test.md](utveckling/bygg-och-test.md),
[specifikation.md, Bygge](../specifikation.md#bygge-och-utvecklingsmiljö).

## Compose profiles

![Compose profiles and which services they start](diagrams/profiler.svg)

The commands per profile are in [drift/kommandon.md](drift/kommandon.md); the user's standalone stack in [deploy/compose.yaml](../deploy/compose.yaml).

The watch services (WP11) are in the profiles `gpu` (`docmirror-watch`), `cpu`
(`docmirror-watch-cpu`), `cpu-vlm`/`cpu-vlm-vllm` (`docmirror-watch-cpu-vlm`) and `mock`
(`docmirror-watch-mock`), with `restart: unless-stopped` and the healthcheck
`healthcheck --watch`. The profile `mock` also has `docmirror-watch-live` and
`itest-watch` for the live test (named volume as `SRC`, tmpfs volume as `DST`).
The diagram above does not show them.
