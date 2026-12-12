# Integration tests

Purpose: tests against mocks (the `mock` profile), the live watch test, the `svg-worker` build and the `#[ignore]`-marked tests against real models on GPU and CPU.

The `mock` profile (the VLM and SVG route without a GPU; `docling` against `mock-granite`):

```sh
docker compose --profile mock build                              # docmirror + mock-openai
docker compose --profile mock run --rm docmirror-mock convert /src /dst
docker compose --profile mock run --rm itest-mock                # vlm_mock_live + svg_mock_live (real docling-rs → mocks)
MOCK_SVG=broken docker compose --profile mock up -d --force-recreate mock-svg
MOCK_SVG=broken docker compose --profile mock run --rm itest-mock # svg_mock_live: vector_failed-raster, partial
docker compose --profile mock logs mock-granite                  # one JSON line per call (model, prompt, temperature, max_tokens …)
docker compose --profile mock down
docker compose --profile mock config -q
```

Number of SVG calls: `docker compose --profile mock logs --no-log-prefix mock-svg | grep -c '"event":"chat"'`.

Live watch test (WP11, the `mock` profile; `docmirror-watch-live` watches a named volume, `itest-watch` creates/changes/deletes files from another container and measures the time until `DST`):

```sh
docker compose --profile mock run --rm itest-watch                                  # inotify (default)
WATCH_EVENTS=off WATCH_POLL_SECS=5 docker compose --profile mock up -d --wait --force-recreate docmirror-watch-live
WATCH_EXPECT=polling WATCH_MAX_LATENCY_SECS=15 docker compose --profile mock run --rm --no-deps itest-watch
docker compose --profile mock down && docker volume rm docmirror_watch-live-src docmirror_watch-live-dst docmirror_watch-live-state   # not down -v: that also deletes state and the cargo volumes
```

The `svg-worker` image (only the build can be tried without a GPU; the base image is about 10 GB):

```sh
docker build -f docker/svg-worker.Dockerfile -t docmirror-svg-worker:local docker
docker compose --profile gpu build svg-worker
```

`mock-openai` is controlled with `MOCK_MODE=granite|svg`, `MOCK_SERVED_MODEL`, `MOCK_SVG=ok|broken|huge|first-broken-then-ok` (in compose `MOCK_SVG` from `.env`), `MOCK_HUGE_BYTES`, `MOCK_DOCLANG_FILE` (custom DocLang response), `MOCK_WAKE_DELAY_MS` and `MOCK_START_ASLEEP` (sleep mode, WP11.2). Do not combine `mock` with `gpu`.

GPU-dependent integration tests are `#[ignore]` and are run explicitly on a GPU machine. `gpu_live_granite` (real `granite-vlm`, scanned PDF via VLM):

```sh
docker compose --profile gpu up -d docling granite-vlm
docker compose --profile dev run --rm --no-deps -e DOCLING_URL=http://docling:5001 \
  -e VLM_URL=http://granite-vlm:8000/v1 -e DOCMIRROR_VLM_MODEL=500m itest \
  cargo test --locked --test vlm_live -- --ignored gpu_live_granite --nocapture
```

`gpu_live_sleep` (WP11.2: putting `granite-vlm` and `svg-worker` to sleep and waking them, `/v1/models` during sleep, a conversion that wakes a sleeping `granite-vlm`):

```sh
MODEL_GATE=vllm-sleep docker compose --profile gpu up -d --wait docling granite-vlm svg-worker
docker compose --profile dev run --rm --no-deps -e DOCLING_URL=http://docling:5001 \
  -e VLM_URL=http://granite-vlm:8000/v1 -e SVG_URL=http://svg-worker:8000/v1 itest \
  cargo test --locked --test vlm_live -- --ignored gpu_live_sleep --nocapture
```

`cpu_live_granite` (real Granite 500M on CPU, the `cpu-vlm` profile):

```sh
docker compose --profile cpu-vlm up -d --wait docling granite-cpu
docker compose --profile dev run --rm --no-deps -e DOCLING_URL=http://docling:5001 \
  -e VLM_URL=http://granite-vlm:8000/v1 itest cargo test --locked --test vlm_live -- --ignored cpu_live_granite --nocapture
```

Test names and conventions: [crates/docmirror/docs/testning.md](../../crates/docmirror/docs/testning.md). The mock: [crates/mock-openai/AGENTS.md](../../crates/mock-openai/AGENTS.md).
