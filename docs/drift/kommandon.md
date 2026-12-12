# Körkommandon per profil

Syfte: köra `convert`, `evaluate`, `watch` och `check` med compose. Bygg och test står i [docs/utveckling/bygg-och-test.md](../utveckling/bygg-och-test.md), profilerna i [docs/drift/profiler.md](profiler.md).

## Grundprofilerna, utvärdering och bevakning

Körning per profil:

```sh
# Modellvikter (en gång, kräver internet; enda tjänsten på nätverket egress)
docker compose --profile fetch-models run --rm fetch-models

# gpu: docling + granite-vlm + svg-worker
docker compose --profile gpu run --rm docmirror convert /src /dst [--model 500m|2b] [--force] [--force-svg] [--prune] [--dry-run]
# gpu med sömnläge (WP11.2): MODEL_GATE=vllm-sleep i .env, starta om granite-vlm och svg-worker;
# --sleep-after söver dem när körningen är klar (watch söver efter idle_secs)
docker compose --profile gpu run --rm docmirror convert /src /dst --sleep-after

# cpu: bara docling på CPU; --no-vlm och --no-svg är implicita (DOCMIRROR_NO_VLM/NO_SVG)
docker compose --profile cpu run --rm docmirror-cpu convert /src /dst

# docling-py: Python-docling-serve i stället för Rust-porten (CPU, ingen VLM/SVG)
docker compose --profile docling-py run --rm docmirror-py convert /src /dst

# Utvärdering (FR-21): convert i processen + rapport <state>/reports/eval-<datum>.md
# och bilder i eval-<datum>/ (utanför DST). Frågor: --questions eller /config/questions.jsonl.
docker compose --profile cpu run --rm -v ./tests/fixtures/questions.jsonl:/config/questions.jsonl:ro \
  docmirror-cpu evaluate /src /dst [--force] [--report-dir DIR] [--note TEXT] [--fail-under 0.9]
# 500M mot 2B: en körning per GRANITE_MODEL (granite-vlm serverar en modell åt gången)
GRANITE_MODEL=2b docker compose --profile gpu run --rm docmirror evaluate /src /dst --force --note "2B"
docker compose --profile cpu run --rm docmirror-cpu evaluate /src /dst --no-convert   # bara analys


# Bevakning (WP11): långlivad tjänst i stället för nattlig timer (docs/drift/bevakning.md)
docker compose --profile cpu up -d docmirror-watch-cpu            # gpu: docmirror-watch, mock: docmirror-watch-mock
docker compose --profile cpu run --rm docmirror-cpu watch /src /dst [--poll-interval SECS] [--settle SECS] [--events auto|on|off] [--no-prune] [--discard-journal]
docker compose --profile cpu exec docmirror-watch-cpu /docmirror healthcheck --watch

# Validera compose-filen per profil
docker compose --profile gpu config -q
```

## CPU-modeller och fjärrmotorer (WP10)

```sh
docker compose --profile cpu-vlm run --rm docmirror-cpu-vlm convert /src /dst
docker compose --profile cpu-svg run --rm docmirror-cpu-svg convert /src /dst
docker compose --profile cpu-vlm --profile cpu-svg run --rm -e DOCMIRROR_NO_SVG=false docmirror-cpu-vlm convert /src /dst
REMOTE_VLM_URL=https://vlm.example/v1 REMOTE_VLM_API_KEY=… docker compose --profile remote run --rm docmirror-remote convert /src /dst
```

## Kontroll av ett befintligt `DST`

Invarianterna för ett befintligt `DST` kontrolleras med runtime-avbilden: `docker compose --profile cpu run --rm --no-deps docmirror-cpu check /dst` (slutkod 0 = inga brott, 1 = brott; brotten listas i JSON-raden `{"check":…}`). Samma kontroll som test: `docker compose --profile dev run --rm -v <DST>:/e2e:ro -e DOCMIRROR_CHECK_DST=/e2e test cargo test --locked --test docling_live -- --ignored check_dst_from_env`.


## Slutkoder och flaggor

- `convert`: 0 utan fel, 2 om någon fil fick `failed`, 1 vid fatalt fel, 130 efter SIGTERM/SIGINT ([0038](../beslut/0038-slutkoder-convert.md), [0100](../beslut/0100-review-09-sigterm.md)). `--dry-run`: [0039](../beslut/0039-torrkorning.md). `--force`/`--force-svg`: [0005](../beslut/0005-force-och-converted-at.md), [0070](../beslut/0070-svg-dedup-och-force-svg.md). `--prune`: [0034](../beslut/0034-borttagning.md).
- `evaluate`: 0, 1 eller 3 ([0082](../beslut/0082-evaluate-slutkod.md)); flaggorna i [0075](../beslut/0075-evaluate-cli.md) och [0088](../beslut/0088-evaluate-report-label.md).
- `watch`: 0 efter SIGTERM i vila, 130 om en pass avbryts, 1 vid fatalt fel ([0117](../beslut/0117-watch-drift.md)).
- `check`: 0 = inga brott, 1 = brott eller oläsbart `DST` ([0087](../beslut/0087-check-underkommando.md)).
