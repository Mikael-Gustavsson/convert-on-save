# Open questions

Purpose: everything that is not yet verified or decided, grouped by what is required to close the question. The origin (work package or step 0) is given in the item or in parentheses. A closed question is removed here and, if needed, becomes a decision in [docs/beslut/](beslut/README.md).

## Requires a GPU machine

- transformers version in `vllm/vllm-openai:v0.35.0` (requires ≥ 5.23.0 for Granite Docling V2); to be checked on a GPU machine. *(Step 0)*
- WP6, GPU only (`scripts/release-check.sh --gpu`): `gpu_live_granite`, that `granite-vlm` starts with the script (500m and 2b, offline with pinned revision), `--gpu-memory-utilization` for 500m and 2b together with `svg-worker`, that vLLM v0.35.0 accepts `mm_processor_kwargs.fine_route` from docling, VLM times per page and Swedish quality on `skannat-avtal.pdf`.
- WP7, GPU only: `gpu_live_svg`, that `svg-worker` starts (patched processor, cuDNN 9.24 via `LD_LIBRARY_PATH`, `--compilation-config`, offline with pinned revision) and responds with valid SVG on the corpus's diagrams at temperature 0 and 0.3 (step 0 item 5); `SVG_GPU_MEMORY_UTILIZATION` 0.55 together with `granite-vlm`; time per SVG and how often `max_tokens` 30000 or `max_svg_bytes` 1 MiB is hit; whether `top_k: 0` is accepted by vLLM 0.33.0 (the reference client sends it).
- WP8, GPU only: `evaluate` in the profile `gpu` with real models (share of image text as `<text>` in Unlimited-SVG's output, SVG sizes, VLM times per page, 500M versus 2B), and manual observations in the report. `resvg` does not render text in `FROM scratch` (no fonts); if you want to see the text in the PNGs, the report can be run with `--no-convert` in an image with fonts.
- The GPU memory split: `--gpu-memory-utilization` 0.30 (`granite-vlm`) and 0.55 (`svg-worker`) are preliminary ([0011](beslut/0011-gpu-minne-preliminart.md), step 0 item 2).
- WP11.2, GPU only (`gpu_live_sleep`, `scripts/release-check.sh --gpu` starts with `MODEL_GATE=vllm-sleep`): that `granite-vlm` (vLLM 0.35.0 with MTP and `--api-server-count 2`) and `svg-worker` (vLLM 0.33.0, patched) start and sleep with `--enable-sleep-mode`, the wake-up time, and that `/v1/models` responds during sleep ([0120](beslut/0120-modellgrind-vllm-somn.md)). Errors are reported as bugs; the default is `MODEL_GATE=none`.

## Model quality and OCR

- Swedish quality in Granite Docling V2 (Swedish is missing from the model card's language list). *(Step 0)*
- Whether `ocr_lang = "swe+eng"` works in docling-rs (only `swe` is verified). *(Step 0)*
- The classification thresholds (`diagram_max_unique_colors`, `diagram_min_flat_ratio`) are calibrated on four synthetic images; the evaluation (WP8) is to test them on real photos, JPEG diagrams and scanned pages. *(WP7)*

## Real documents (first run 2026-12-17)

- Embedded SVG images in Word documents are rejected (`okänt bildformat (angiven typ image/svg+xml)`, `crates/docmirror/src/images.rs`), and the document becomes `partial`. In a real project share of 1,989 files this was the only cause of `partial`: 211 images in 70 of 723 Word documents. To be decided: store such an SVG as an asset after the same validation as Unlimited-SVG's output, or skip it without `partial` when Word also supplies a raster fallback.
- The old Office formats (`.doc`, `.xls`, `.ppt`), `.msg` and `.eps` are `unsupported`. The share held 23, 8 and 56 of them; whether they should be converted is not decided.
- A PDF with a very large page (a roll-up banner, 7228x17008 px when rendered) fails with HTTP 500 from docling: over the 15000 px cap per side. Docling's message suggests raising `DOCLING_RS_MAX_RENDER_PIXELS`; not tested, nor is the effect on memory.
- A polling pass over 1,989 files took about 90 s on a Windows bind mount, with nothing changed and one failed file to retry. [bevakning.md](drift/bevakning.md) gives about 1 minute per 20,000 unchanged files. The cause is not investigated. With the default poll interval of 60 s, `watch` is then working more than half the time (low CPU use); by the rule of thumb in bevakning.md the interval should be at least 15 minutes here.
- A file that always fails is retried in every pass (`Reason::Retry`, `crates/docmirror/src/pipeline.rs`). To be decided: skip the retry until the file changes when the error is permanent.

## CPU models (WP10)

- Granite 2B on CPU has not been run through docling (only directly in step 0).
- `granite-cpu-vllm` was started in step 0 but not run through docmirror.
- The SVG quality on CPU has only been tried on the org chart.

## Remote engines

- The profile `remote` is tested against TLS mocks, not against a real remote service *(WP10)*.

## Docling backends

- The `py` backend is tested against the mock and the compat fixture, not against a running `docling-serve` (the profile `docling-py`); in particular `ocr_lang` (Tesseract code `swe` versus BCP-47 `sv`) and the VLM preset need verification. *(WP5)*

## Watching (WP11)

- 11.2 is implemented but not verified on GPU (see "Requires a GPU machine"); 11.4 is withdrawn (decision 0119). `docmirror-watch` in `gpu` still depends on the model services being healthy at start.
- The cost of polling over SMB/NFS on large trees is not measured.
- inotify on overlay has only been tried in the container with a named volume.
- **No lock between `watch` and `convert`.** If `convert` runs while `watch` is working against the same `DST` and `state`, `docmirror check` can see assets without an entry until the next pass has cleaned up (seen 2026-12-12 with `deploy/compose.yaml`). An exclusive lock file in `state_dir` (`std::fs::File::try_lock`) would be the fix, but locking through Docker Desktop's bind mounts on Windows and macOS has not been tested. For now the quick start says that watching must be stopped before `convert`.

## Release check on GitHub (decision 0125)

- Step d compiles the test binaries from scratch in the cargo volumes (about 4 min per run), because the volumes do not survive between runs. Options: an image target with prebuilt test binaries that the `itest` services run, or saving the volumes with `actions/cache` (several GB, close to the 10 GB cache limit per repository).

## Delivery (decision 0121)

- The images are built only for `linux/amd64`; arm64 requires `docling-rs-serve` to exist for arm64 and the torch wheels in the CPU images to be pinned for aarch64 as well.
- The packages on ghcr.io may become private at the first publication; the visibility is changed by hand (the workflow warns).
- The standalone stack has been tried with Docker Desktop on Windows and in GitHub Actions (Ubuntu), not with Podman or on macOS.
- The standalone GPU stack (`deploy/compose.gpu.yaml`, decision 0123) is only checked with `compose config`; it has not been started on a GPU. The requirements in [docs/drift/gpu.md](drift/gpu.md) (about 24 GB of GPU memory for both models, 8 GB for Granite, 16 GB for Unlimited-SVG, driver 580 or newer, Turing or newer) are estimates. Reports from users ([GPU setup report](https://github.com/Mikael-Gustavsson/convert-on-save/issues/new?template=gpu-setup.yml)) close the items under "Requires a GPU machine".
