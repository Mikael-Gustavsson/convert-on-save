# AGENTS.md – docker/

Syfte: Dockerfilerna för alla egna avbilder och reglerna för tredjepartsavbilder. `compose.yaml` ligger i roten och beskrivs i [docs/drift/profiler.md](../docs/drift/profiler.md). Reglerna i [rotens AGENTS.md](../AGENTS.md) gäller också.

## Regler

- **Tredjepartsavbilder låses med tagg + digest**, i Dockerfilerna, `compose.yaml` och `deploy/compose.yaml`. Byt aldrig tagg utan ny digest.
- `docmirror`, `granite-cpu` och `svg-cpu` publiceras på ghcr.io av `.github/workflows/release.yml` (bara `linux/amd64`). En ändring av en tjänst i `compose.yaml` som också finns i `deploy/compose.yaml` görs i båda.
- **Paket patchas bara i `svg-worker.Dockerfile`**, vid build, versionslåst och verifierat; aldrig i andra avbilder och aldrig vid körning.
- `docmirror`- och `mock-openai`-avbilderna är `FROM scratch` utan skal, `USER 65532:65532`; hälsokontroller är underkommandon ([0085](../docs/beslut/0085-runtime-utan-skal.md)).
- CPU-modellservrarna kör som `USER 65532:65532`, skrivskyddat, `HF_HUB_OFFLINE=1`, vikter från volymen `models`.
- Ingen ML-runtime i `docmirror`-avbilden. Modelltjänsterna når inget nätverk utåt (`backend` är `internal: true`).
- Byggkontext: roten för `docmirror.Dockerfile` (styrs av `.dockerignore` i roten), `docker/` för övriga (styrs av `docker/.dockerignore`). Dokumentation (`*.md`, `docs/`) ska inte hamna i någon byggkontext.
- En ny licens i ett Rust-beroende bryter licenssteget med flit ([docker/docs/licenser.md](docs/licenser.md)).

## Uppgift → läs detta

| Uppgift | Läs |
|---|---|
| Vilken avbild, tagg och digest | [docker/docs/avbilder.md](docs/avbilder.md) |
| Stegen i `docmirror.Dockerfile` | [docker/docs/docmirror-dockerfile.md](docs/docmirror-dockerfile.md) |
| `svg-worker`: patch och start | [docker/docs/svg-worker.md](docs/svg-worker.md) |
| CPU-modellservrarna | [docker/cpu-server/AGENTS.md](cpu-server/AGENTS.md) |
| Licenstexter (`cargo-about`) | [docker/docs/licenser.md](docs/licenser.md) |
| Testkorpusens generator (`fixtures.Dockerfile`) | [tests/fixtures/AGENTS.md](../tests/fixtures/AGENTS.md) |
| Tjänster, profiler, nätverk, volymer | [docs/drift/profiler.md](../docs/drift/profiler.md) |
| Publicering på ghcr.io, `deploy/compose.yaml` | [docs/utveckling/release.md](../docs/utveckling/release.md), [0121](../docs/beslut/0121-leverans-ghcr-och-fristaende-compose.md) |

## Kommandon

```sh
docker build -f docker/docmirror.Dockerfile --target test .
docker build -f docker/docmirror.Dockerfile --target runtime -t docmirror:dev .
docker build -f docker/granite-cpu.Dockerfile --target test docker
docker build -f docker/svg-worker.Dockerfile -t docmirror-svg-worker:local docker
```
