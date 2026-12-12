# Integrationstester

Syfte: tester mot mockar (profilen `mock`), levande bevakningstest, `svg-worker`-bygget och de `#[ignore]`-märkta testerna mot riktiga modeller på GPU och CPU.

Profilen `mock` (VLM- och SVG-vägen utan GPU; `docling` mot `mock-granite`):

```sh
docker compose --profile mock build                              # docmirror + mock-openai
docker compose --profile mock run --rm docmirror-mock convert /src /dst
docker compose --profile mock run --rm itest-mock                # vlm_mock_live + svg_mock_live (riktig docling-rs → mockar)
MOCK_SVG=broken docker compose --profile mock up -d --force-recreate mock-svg
MOCK_SVG=broken docker compose --profile mock run --rm itest-mock # svg_mock_live: vector_failed-raster, partial
docker compose --profile mock logs mock-granite                  # JSON-rad per anrop (model, prompt, temperature, max_tokens …)
docker compose --profile mock down
docker compose --profile mock config -q
```

Antal SVG-anrop: `docker compose --profile mock logs --no-log-prefix mock-svg | grep -c '"event":"chat"'`.

Levande bevakningstest (WP11, profilen `mock`; `docmirror-watch-live` bevakar en namngiven volym, `itest-watch` skapar/ändrar/tar bort filer från en annan container och mäter tiden till `DST`):

```sh
docker compose --profile mock run --rm itest-watch                                  # inotify (standard)
WATCH_EVENTS=off WATCH_POLL_SECS=5 docker compose --profile mock up -d --wait --force-recreate docmirror-watch-live
WATCH_EXPECT=polling WATCH_MAX_LATENCY_SECS=15 docker compose --profile mock run --rm --no-deps itest-watch
docker compose --profile mock down && docker volume rm docmirror_watch-live-src docmirror_watch-live-dst docmirror_watch-live-state   # inte down -v: det tar även bort state och cargo-volymerna
```

`svg-worker`-avbilden (bara bygget går att prova utan GPU; basavbilden är cirka 10 GB):

```sh
docker build -f docker/svg-worker.Dockerfile -t docmirror-svg-worker:local docker
docker compose --profile gpu build svg-worker
```

`mock-openai` styrs med `MOCK_MODE=granite|svg`, `MOCK_SERVED_MODEL`, `MOCK_SVG=ok|broken|huge|first-broken-then-ok` (i compose `MOCK_SVG` från `.env`), `MOCK_HUGE_BYTES`, `MOCK_DOCLANG_FILE` (eget DocLang-svar), `MOCK_WAKE_DELAY_MS` och `MOCK_START_ASLEEP` (sömnläget, WP11.2). Kombinera inte `mock` med `gpu`.

GPU-beroende integrationstester är `#[ignore]` och körs uttryckligen på en GPU-maskin. `gpu_live_granite` (riktig `granite-vlm`, skannad PDF via VLM):

```sh
docker compose --profile gpu up -d docling granite-vlm
docker compose --profile dev run --rm --no-deps -e DOCLING_URL=http://docling:5001 \
  -e VLM_URL=http://granite-vlm:8000/v1 -e DOCMIRROR_VLM_MODEL=500m itest \
  cargo test --locked --test vlm_live -- --ignored gpu_live_granite --nocapture
```

`gpu_live_sleep` (WP11.2: söva och väcka `granite-vlm` och `svg-worker`, `/v1/models` under sömn, en konvertering som väcker en sövd `granite-vlm`):

```sh
MODEL_GATE=vllm-sleep docker compose --profile gpu up -d --wait docling granite-vlm svg-worker
docker compose --profile dev run --rm --no-deps -e DOCLING_URL=http://docling:5001 \
  -e VLM_URL=http://granite-vlm:8000/v1 -e SVG_URL=http://svg-worker:8000/v1 itest \
  cargo test --locked --test vlm_live -- --ignored gpu_live_sleep --nocapture
```

`cpu_live_granite` (riktig Granite 500M på CPU, profilen `cpu-vlm`):

```sh
docker compose --profile cpu-vlm up -d --wait docling granite-cpu
docker compose --profile dev run --rm --no-deps -e DOCLING_URL=http://docling:5001 \
  -e VLM_URL=http://granite-vlm:8000/v1 itest cargo test --locked --test vlm_live -- --ignored cpu_live_granite --nocapture
```

Testnamn och konventioner: [crates/docmirror/docs/testning.md](../../crates/docmirror/docs/testning.md). Mocken: [crates/mock-openai/AGENTS.md](../../crates/mock-openai/AGENTS.md).
