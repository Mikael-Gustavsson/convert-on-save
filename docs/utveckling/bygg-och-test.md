# Building and testing

Purpose: the development commands, the multi-stage build's targets and tests against real Docling. Integration tests with mocks, `watch`, GPU and CPU models are described in [docs/utveckling/integrationstester.md](integrationstester.md).


**The agent must not assume or install a local Rust or Python toolchain.** The only thing required on the host is Docker (with BuildKit and compose v2) or Podman.

One-time settings per clone:

```sh
git config --local core.hooksPath .githooks   # pre-commit runs lint + test in a container
cp .env.example .env                          # set SRC_PATH, DST_PATH, SOURCE_URL_BASE
```

Development (the `dev` profile, source code bind-mounted at `/work`, cargo cache in named volumes):

```sh
docker compose --profile dev run --rm fmt      # cargo fmt --all (writes to the source tree)
docker compose --profile dev run --rm lint     # cargo fmt --check + clippy -D warnings
docker compose --profile dev run --rm test     # cargo test --locked
```

The same checks as a multi-stage build (what pre-commit and CI run):

```sh
docker build -f docker/docmirror.Dockerfile --target lint .
docker build -f docker/docmirror.Dockerfile --target test .
docker build -f docker/docmirror.Dockerfile --target runtime -t docmirror:dev .
docker run --rm docmirror:dev --help
docker run --rm docmirror:dev healthcheck      # code 0 if the configuration can be read and is valid
docker compose build docmirror                 # the same runtime image via compose
```

Update `Cargo.lock` (e.g. after changed dependencies):

```sh
docker compose --profile dev run --rm test cargo update --workspace
```

The stages in `docker/docmirror.Dockerfile`: [docker/docs/docmirror-dockerfile.md](../../docker/docs/docmirror-dockerfile.md). The pre-commit hook builds `lint` and `test` if any staged file is outside `docs/` and is not an `.md` file.

## Tests against real Docling

Integration tests against real `docling-rs-serve` (CPU) are `#[ignore]` and named `docling_live_*`; the `itest` service starts `docling` (the `dev` profile) and runs them:

```sh
docker compose --profile dev run --rm itest   # cargo test -- --ignored docling_live, DOCLING_URL=http://docling:5001
docker compose --profile dev down             # stops docling again
```

The question check (`questions.jsonl`, the same implementation as `evaluate`: keywords case-insensitively on the same line in any `.md`, source from the front matter, location from the nearest marker) and the invariants against an existing `DST`; `DOCMIRROR_EXPECT_MISSES=q06,q07` accepts named misses (e.g. in the `mock` profile, where the mock VLM replaces the scanned PDF's text):

```sh
docker compose --profile dev run --rm -v <DST>:/e2e:ro -e DOCMIRROR_CHECK_DST=/e2e test \
  cargo test --locked --test docling_live -- --ignored questions_from_env --nocapture
```

## Tests of the CPU model servers

```sh
docker build -f docker/granite-cpu.Dockerfile --target test docker   # pytest
docker build -f docker/svg-cpu.Dockerfile --target test docker
```

More: [docker/cpu-server/AGENTS.md](../../docker/cpu-server/AGENTS.md).

## Running from source (the repo's `compose.yaml`)

Users without a clone follow [deploy/README.md](../../deploy/README.md). With a clone the images are built locally and all profiles are available (GPU, `mock`, `remote`, `docling-py`, `dev`; [docs/drift/profiler.md](../drift/profiler.md)). The `cpu` profile requires no GPU.

Linux:

```sh
git clone https://github.com/Mikael-Gustavsson/convert-on-save.git
cd convert-on-save
cp .env.example .env
# Edit .env: SRC_PATH=/srv/projekt, DST_PATH=/srv/projekt-md,
# SOURCE_URL_BASE=file://filserver.example/projekt/
mkdir -p /srv/projekt-md
sudo chown 65532:65532 /srv/projekt-md          # the container runs as 65532
docker compose --profile cpu build docmirror-cpu
docker compose --profile cpu run --rm docmirror-cpu convert /src /dst
docker compose --profile cpu down               # stops docling
```

Windows (PowerShell, Docker Desktop):

```powershell
git clone https://github.com/Mikael-Gustavsson/convert-on-save.git
cd convert-on-save
Copy-Item .env.example .env
# Edit .env, e.g. SRC_PATH=D:/projekt, DST_PATH=D:/projekt-md (forward slashes)
New-Item -ItemType Directory -Force D:\projekt-md
docker compose --profile cpu build docmirror-cpu
docker compose --profile cpu run --rm docmirror-cpu convert /src /dst
docker compose --profile cpu down
```

Git Bash: set `MSYS_NO_PATHCONV=1`, otherwise `/src` and `/dst` are rewritten to Windows paths. Watching and one-off runs: [docs/drift/bevakning.md](../drift/bevakning.md). Evaluation with the test corpus questions:

```sh
docker compose --profile cpu run --rm \
  -v ./tests/fixtures/questions.jsonl:/config/questions.jsonl:ro \
  docmirror-cpu evaluate /src /dst --force --report-label cpu --fail-under 0.9
```

`evaluate` runs `convert` and writes a report outside `DST`: throughput per file type, status distribution, SVG statistics, how much image text became `<text>` in the SVGs, original next to rendered SVG, and the search and traceability test. Reports from the release check: [reports/](../../reports/).
