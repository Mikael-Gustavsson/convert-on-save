# Bygga och testa

Syfte: utvecklingskommandona, flerstegsbyggets mål och tester mot riktig Docling. Integrationstester med mockar, `watch`, GPU och CPU-modeller står i [docs/utveckling/integrationstester.md](integrationstester.md).


**Agenten får inte anta eller installera en lokal Rust- eller Python-verktygskedja.** Det enda som krävs på värden är Docker (med BuildKit och compose v2) eller Podman.

Engångsinställningar per klon:

```sh
git config --local core.hooksPath .githooks   # pre-commit kör lint + test i container
cp .env.example .env                          # sätt SRC_PATH, DST_PATH, SOURCE_URL_BASE
```

Utveckling (profilen `dev`, källkoden bind-monterad på `/work`, cargo-cache i namngivna volymer):

```sh
docker compose --profile dev run --rm fmt      # cargo fmt --all (skriver i källträdet)
docker compose --profile dev run --rm lint     # cargo fmt --check + clippy -D warnings
docker compose --profile dev run --rm test     # cargo test --locked
```

Samma kontroller som flerstegsbygge (det som pre-commit och CI kör):

```sh
docker build -f docker/docmirror.Dockerfile --target lint .
docker build -f docker/docmirror.Dockerfile --target test .
docker build -f docker/docmirror.Dockerfile --target runtime -t docmirror:dev .
docker run --rm docmirror:dev --help
docker run --rm docmirror:dev healthcheck      # kod 0 om konfigurationen går att läsa och är giltig
docker compose build docmirror                 # samma runtime-avbild via compose
```

Uppdatera `Cargo.lock` (t.ex. efter ändrade beroenden):

```sh
docker compose --profile dev run --rm test cargo update --workspace
```

Stegen i `docker/docmirror.Dockerfile`: [docker/docs/docmirror-dockerfile.md](../../docker/docs/docmirror-dockerfile.md). Pre-commit-hooken bygger `lint` och `test` om någon staged fil ligger utanför `docs/` och inte är en `.md`-fil.

## Tester mot riktig Docling

Integrationstester mot riktig `docling-rs-serve` (CPU) är `#[ignore]` och heter `docling_live_*`; tjänsten `itest` startar `docling` (profilen `dev`) och kör dem:

```sh
docker compose --profile dev run --rm itest   # cargo test -- --ignored docling_live, DOCLING_URL=http://docling:5001
docker compose --profile dev down             # stoppar docling igen
```

Frågekontrollen (`questions.jsonl`, samma implementation som `evaluate`: sökord skiftlägesokänsligt på samma rad i alla `.md`, källa ur frontmatter, läge ur närmaste markör) och invarianterna mot ett befintligt `DST`; `DOCMIRROR_EXPECT_MISSES=q06,q07` godtar namngivna missar (t.ex. i profilen `mock`, där mock-VLM:en ersätter den skannade PDF:ens text):

```sh
docker compose --profile dev run --rm -v <DST>:/e2e:ro -e DOCMIRROR_CHECK_DST=/e2e test \
  cargo test --locked --test docling_live -- --ignored questions_from_env --nocapture
```

## CPU-modellservrarnas tester

```sh
docker build -f docker/granite-cpu.Dockerfile --target test docker   # pytest
docker build -f docker/svg-cpu.Dockerfile --target test docker
```

Mer: [docker/cpu-server/AGENTS.md](../../docker/cpu-server/AGENTS.md).
