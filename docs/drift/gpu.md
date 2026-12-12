# Running on an NVIDIA GPU

If you have an NVIDIA GPU, docmirror can run both models on it: **Granite Docling V2**
reads scanned pages and **Unlimited-SVG** redraws diagrams as SVG with searchable text.
On the GPU this takes seconds per page or diagram instead of minutes. Everything else
works as in the [quickstart](../../deploy/README.md); you use `compose.gpu.yaml` and
`env.gpu.example` from the release instead of `compose.yaml` and `env.example`.

> **Status:** the GPU stack is new and has not yet been run on GPU hardware by the
> project; it is verified against mocks and its parts on CPU. Section
> [Validate your setup](#validate-your-setup) shows how to confirm that your setup works,
> and how to [report the result](#report-the-result), whether it works or not.

## Requirements

| | |
|---|---|
| GPU | NVIDIA, Turing or newer (Ampere or newer recommended). Estimated GPU memory: **about 24 GB** for both models on one card, about 8 GB for Granite alone, about 16 GB for Unlimited-SVG alone. These figures are estimates and not yet measured. |
| Driver | An NVIDIA driver that supports CUDA 13 (version 580 or newer). |
| Docker | Linux: Docker Engine with compose v2 and the [NVIDIA Container Toolkit](https://docs.nvidia.com/datacenter/cloud-native/container-toolkit/latest/install-guide.html). Windows: Docker Desktop with the WSL2 backend and GPU support. macOS is not supported. |
| Disk | About 35 GB: two vLLM images (about 10 GB each), Docling (about 3 GB) and the weights (1.1 GB Granite 500M, about 6 GB Unlimited-SVG). |
| Network | Internet for the first download and build; after that, the services run without outbound traffic. |

## 1. Download

```sh
mkdir docmirror-gpu && cd docmirror-gpu
base=https://github.com/Mikael-Gustavsson/convert-on-save/releases/latest/download
curl -fL  $base/compose.gpu.yaml -o compose.yaml
curl -fL  $base/env.gpu.example -o .env
curl -fL  $base/docmirror-demo.tar.gz | tar xz        # creates ./demo
mkdir -p dst state
printf 'DOCMIRROR_UID=%s\nDOCMIRROR_GID=%s\n' "$(id -u)" "$(id -g)" >> .env   # Linux only
```

On Windows, use the PowerShell commands from the [quickstart](../../deploy/README.md) with
`compose.gpu.yaml` and `env.gpu.example` as the sources.

## 2. Check that Docker sees the GPU

```sh
docker run --rm --gpus all --entrypoint nvidia-smi \
  vllm/vllm-openai:v0.35.0@sha256:626d4b152473e627bf5e90e91e4e37a654e9e3701c27926e89acec55a6cc3c56
```

You should see your GPU, its memory and a CUDA version of 13.0 or higher. If this fails,
the problem is in the driver or the container toolkit, not in docmirror. The image is the
one Granite runs in, so the download is not wasted.

## 3. Download the weights and build the SVG image

```sh
docker compose --profile fetch-models run --rm fetch-models   # about 7 GB
docker compose build svg-gpu                                  # 10–30 min, about 10 GB
```

`svg-gpu` is built on your machine from this release's tag in the repository. Unlimited-SVG
needs a small patch to vLLM's image processor; the build applies it and fails if it does
not apply exactly. You do not need to clone anything.

## 4. Start

```sh
docker compose up -d
docker compose ps                    # docling, granite-gpu, svg-gpu and docmirror "healthy"
docker compose logs -f docmirror     # "watch pass finished" when a pass is done
```

The first start of the models takes a few minutes (loading the weights and compiling CUDA
graphs). After that, the watcher works as described in the quickstart.

## Choosing models

Set the mode in `.env` (ready-made blocks are in the file), then
`docker compose --profile fetch-models run --rm fetch-models` if new weights are needed,
and `docker compose up -d`:

| Mode | `COMPOSE_PROFILES` | When |
|---|---|---|
| Both | `vlm,svg` | Default. About 24 GB of GPU memory. |
| Granite only | `vlm` | Smaller GPUs; diagrams keep their OCR text as raster images. Set `GRANITE_GPU_MEMORY_UTILIZATION=0.80`. |
| Unlimited-SVG only | `svg` | Scanned pages are read with OCR (Tesseract) only. Set `SVG_GPU_MEMORY_UTILIZATION=0.85`. |

`GRANITE_MODEL=2b` selects the larger Granite model (better on dense pages, more memory).
`MODEL_GATE=vllm-sleep` puts the models to sleep when idle so that the GPU memory is free
between passes; it is off by default.

**GPU memory.** vLLM reserves a fixed share of the card at start: 0.30 for Granite and
0.55 for Unlimited-SVG by default, so that both fit on one card. If a service stops with
an out-of-memory error at start, lower the other share or run one model; if a model has
the card to itself, raise its share.

## Validate your setup

Run these checks once after the setup, and again after a driver, Docker or docmirror
upgrade. They use the demo documents, so set `SRC_PATH=./demo` while validating.

**1. All services are healthy and the right models are loaded.**

```sh
docker compose ps
docker compose logs granite-gpu | grep 'granite-vlm:'    # repository@revision and flags
docker compose logs svg-gpu | grep 'svg-worker:'         # baidu/Unlimited-SVG@b639846… as Unlimited-SVG
nvidia-smi                                               # both vLLM processes use the GPU
```

docmirror also asks each model service for its model name (`/v1/models`) before it
writes anything and stops with an error if it does not match.

**2. A full conversion of the demo documents.**

```sh
docker compose stop docmirror
docker compose run --rm docmirror convert /src /dst --force
```

The last line is the summary, `{"summary":{…}}`. It must contain `"failed":[]`, and
`by_status` must be `{"ok":12,"unsupported":2}` (the demo corpus has two files that are
not supported on purpose, `arkiv.zip` and `ritning.dwg`). `partial` means that a page or
an image failed.

**3. Scanned pages went through Granite** (the demo documents are in Swedish).

```sh
rg -m1 '^route:' dst/avtal/skannat-avtal.pdf.md                 # route: vlm
rg -c 'docmirror:loc page=' dst/avtal/skannat-avtal.pdf.md       # 2 (one per page)
rg -n '18 400 kronor|24 nycklar' dst/avtal/skannat-avtal.pdf.md  # found on page 1 and page 2
```

**4. The diagram became SVG with searchable text.**

```sh
rg -l 'Kerstin Ålund' dst/_assets --glob '*.svg'      # at least one .svg
rg -n 'vector_failed' dst --glob '*.md'               # ideally nothing
```

`vector_failed` means that Unlimited-SVG did not produce valid SVG and the original image
was kept with its OCR text: the text is still searchable, but the diagram was not
vectorised. Occasional cases are normal; if every diagram fails, something is wrong.

**5. The output contract holds, and nothing is converted twice.**

```sh
docker compose run --rm --no-deps docmirror check /dst        # exit code 0
docker compose run --rm docmirror convert /src /dst           # "converted":0
docker compose up -d                                          # start the watcher again
```

If all five checks pass, your setup works. Switch `SRC_PATH` to your own documents,
with a new empty `DST_PATH` and `STATE_PATH`.

## Report the result

Because the GPU stack is new, every report helps, also "it works":
[open a GPU setup report](https://github.com/Mikael-Gustavsson/convert-on-save/issues/new?template=gpu-setup.yml).
It asks for your GPU, driver, the result of the five checks above and the times from the
summary. Attach logs with `docker compose logs --no-color > logs.txt`, and remove any
document content you do not want to share.

## Troubleshooting

- **`could not select device driver "nvidia"`** or **`no CUDA-capable device`**: Docker
  does not see the GPU; check step 2, the NVIDIA Container Toolkit and the driver.
- **`granite-gpu` or `svg-gpu` stays `starting` and is restarted:** look at
  `docker compose logs granite-gpu`. Out of memory: adjust the shares (see Choosing
  models). `CUDA driver version is insufficient`: upgrade the driver.
- **`docker compose build svg-gpu` fails at `patch`:** the patch did not apply to the vLLM
  image. Report it with the build log; it is not something you should fix yourself.
- **Every diagram ends up `vector_failed`:** check `docker compose logs svg-gpu` for
  errors and report them.
- **Model check error at start** (`model … not served`): `GRANITE_MODEL` in `.env` and the
  weights do not match; run `fetch-models` again with the right `FETCH_MODELS`.

More: [operations and watching](bevakning.md), [all settings](konfiguration.md),
[known limitations](../oppna-fragor.md).
