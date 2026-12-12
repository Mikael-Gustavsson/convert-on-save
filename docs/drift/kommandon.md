# Run commands per profile

Purpose: running `convert`, `evaluate`, `watch` and `check` with compose. Build and test are described in [docs/utveckling/bygg-och-test.md](../utveckling/bygg-och-test.md), the profiles in [docs/drift/profiler.md](profiler.md).

## The base profiles, evaluation and watching

Running per profile:

```sh
# Model weights (once, requires internet; the only service on the egress network)
docker compose --profile fetch-models run --rm fetch-models

# gpu: docling + granite-vlm + svg-worker
docker compose --profile gpu run --rm docmirror convert /src /dst [--model 500m|2b] [--force] [--force-svg] [--prune] [--dry-run]
# gpu with sleep mode (WP11.2): MODEL_GATE=vllm-sleep in .env, restart granite-vlm and svg-worker;
# --sleep-after puts them to sleep when the run is finished (watch puts them to sleep after idle_secs)
docker compose --profile gpu run --rm docmirror convert /src /dst --sleep-after

# cpu: only docling on CPU; --no-vlm and --no-svg are implicit (DOCMIRROR_NO_VLM/NO_SVG)
docker compose --profile cpu run --rm docmirror-cpu convert /src /dst

# docling-py: Python docling-serve instead of the Rust port (CPU, no VLM/SVG)
docker compose --profile docling-py run --rm docmirror-py convert /src /dst

# Evaluation (FR-21): in-process convert + report <state>/reports/eval-<date>.md
# and images in eval-<date>/ (outside DST). Questions: --questions or /config/questions.jsonl.
docker compose --profile cpu run --rm -v ./tests/fixtures/questions.jsonl:/config/questions.jsonl:ro \
  docmirror-cpu evaluate /src /dst [--force] [--report-dir DIR] [--note TEXT] [--fail-under 0.9]
# 500M vs 2B: one run per GRANITE_MODEL (granite-vlm serves one model at a time)
GRANITE_MODEL=2b docker compose --profile gpu run --rm docmirror evaluate /src /dst --force --note "2B"
docker compose --profile cpu run --rm docmirror-cpu evaluate /src /dst --no-convert   # analysis only


# Watching (WP11): long-lived service instead of a nightly timer (docs/drift/bevakning.md)
docker compose --profile cpu up -d docmirror-watch-cpu            # gpu: docmirror-watch, mock: docmirror-watch-mock
docker compose --profile cpu run --rm docmirror-cpu watch /src /dst [--poll-interval SECS] [--settle SECS] [--events auto|on|off] [--no-prune] [--discard-journal]
docker compose --profile cpu exec docmirror-watch-cpu /docmirror healthcheck --watch

# Validate the compose file per profile
docker compose --profile gpu config -q
```

## CPU models and remote engines (WP10)

```sh
docker compose --profile cpu-vlm run --rm docmirror-cpu-vlm convert /src /dst
docker compose --profile cpu-svg run --rm docmirror-cpu-svg convert /src /dst
docker compose --profile cpu-vlm --profile cpu-svg run --rm -e DOCMIRROR_NO_SVG=false docmirror-cpu-vlm convert /src /dst
REMOTE_VLM_URL=https://vlm.example/v1 REMOTE_VLM_API_KEY=… docker compose --profile remote run --rm docmirror-remote convert /src /dst
```

## Checking an existing `DST`

The invariants of an existing `DST` are checked with the runtime image: `docker compose --profile cpu run --rm --no-deps docmirror-cpu check /dst` (exit code 0 = no violations, 1 = violations; the violations are listed in the JSON line `{"check":…}`). The same check as a test: `docker compose --profile dev run --rm -v <DST>:/e2e:ro -e DOCMIRROR_CHECK_DST=/e2e test cargo test --locked --test docling_live -- --ignored check_dst_from_env`.


## Exit codes and flags

- `convert`: 0 without errors, 2 if some file got `failed`, 1 on a fatal error, 130 after SIGTERM/SIGINT ([0038](../beslut/0038-slutkoder-convert.md), [0100](../beslut/0100-review-09-sigterm.md)). `--dry-run`: [0039](../beslut/0039-torrkorning.md). `--force`/`--force-svg`: [0005](../beslut/0005-force-och-converted-at.md), [0070](../beslut/0070-svg-dedup-och-force-svg.md). `--prune`: [0034](../beslut/0034-borttagning.md).
- `evaluate`: 0, 1 or 3 ([0082](../beslut/0082-evaluate-slutkod.md)); the flags in [0075](../beslut/0075-evaluate-cli.md) and [0088](../beslut/0088-evaluate-report-label.md).
- `watch`: 0 after SIGTERM while idle, 130 if a pass is interrupted, 1 on a fatal error ([0117](../beslut/0117-watch-drift.md)).
- `check`: 0 = no violations, 1 = violations or unreadable `DST` ([0087](../beslut/0087-check-underkommando.md)).
