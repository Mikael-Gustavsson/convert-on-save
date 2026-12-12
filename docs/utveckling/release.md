# Release

Syfte: hur en release kontrolleras och görs. Skriptets detaljer står i [scripts/AGENTS.md](../../scripts/AGENTS.md).

Release-kontroll (PRD avsnitt 10; release-agenten `.claude/agents/release.md` kör den före tagg och GitHub-release):

```sh
scripts/release-check.sh [--allow-dirty] [--gpu] [--cpu-models] [--watch] [--with-svg-worker] [--update-reports] [--keep] [--verbose]
# sammanfattning: <tmp>/release-check-summary.md, loggar: <tmp>/logs/<steg>.log
```

## Steg i release-kontrollen

| Steg | Innehåll | Flagga |
|---|---|---|
| a git | ren arbetskopia, `Cargo.lock` incheckad | `--allow-dirty` ger bara varning |
| b compose | `config -q` för alla profiler och kombinationer | |
| c build | `lint`, `test`, `runtime` (`docmirror:release`), `mock-openai`; avbilden utan skal | |
| d itest | `docling_live` (dev), `vlm_mock_live`/`svg_mock_live` (mock) | |
| e e2e-cpu | korpusen, `evaluate --fail-under 1.0`, andra körningen 0, `--force`, `docmirror check` | |
| f e2e-mock | `MOCK_SVG=ok` (`--fail-under 0.9`) och `MOCK_SVG=broken` | |
| g svg-worker | bygg `docker/svg-worker.Dockerfile` | `--with-svg-worker` |
| h gpu | `gpu_live_granite`, `gpu_live_svg`, `gpu_live_sleep` (tjänsterna med `MODEL_GATE=vllm-sleep`); utan GPU `skipped (no GPU)` | `--gpu` |
| i cpu-models | `cpu-vlm` med riktig Granite 500M på CPU | `--cpu-models` |
| j watch | `docmirror-watch-live` + `watch_mock_live` (inotify och polling) | `--watch` |
| k deploy | den fristående stacken: `deploy/compose.yaml` + `env.example` i en tom katalog med avbilden från c; taggarna = versionen, `config` för alla lägen, `up -d` frisk, `check`, sökning, andra körningen 0 | |

## Release-agenten

`.claude/agents/release.md` släpper bara när kontrollen är grön: version ur `[workspace.package]`, tagg `v<version>` som inte får finnas, `CHANGELOG.md`-post, annoterad tagg och `gh release create --verify-tag`, väntar på arbetsflödet `release.yml` och kontrollerar att filerna finns och att avbilderna går att hämta anonymt. Kända begränsningar i release-anteckningarna tas ur [docs/oppna-fragor.md](../oppna-fragor.md).

## Beslut

[0084](../beslut/0084-release-check-skript.md), [0085](../beslut/0085-runtime-utan-skal.md), [0086](../beslut/0086-gpu-detektering.md), [0090](../beslut/0090-release-agenten.md), [0091](../beslut/0091-readme-och-changelog.md), [0111](../beslut/0111-release-check-cpu-models.md), [0088](../beslut/0088-evaluate-report-label.md), [0083](../beslut/0083-reports-i-repot.md), [0121](../beslut/0121-leverans-ghcr-och-fristaende-compose.md). Resultat: [docs/resultat.md](../resultat.md).

## Publicering (ghcr.io och releasens filer)

`.github/workflows/release.yml` startar när en GitHub-release publiceras (eller `gh workflow run release.yml -f tag=v<version>`):

1. **version**: taggen = `[workspace.package]` = taggarna i `deploy/compose.yaml`.
2. **images**: bygger `runtime` ur `docker/docmirror.Dockerfile`, `docker/granite-cpu.Dockerfile` och `docker/svg-cpu.Dockerfile` för `linux/amd64` och publicerar `ghcr.io/mikael-gustavsson/{docmirror,docmirror-granite-cpu,docmirror-svg-cpu}` med taggarna `<version>`, `<major>.<minor>` och `latest`.
3. **assets**: skriver in digesterna i en kopia av `deploy/compose.yaml`, packar testkorpusen som `docmirror-demo.tar.gz` (`demo/`), röktestar stacken med de publicerade avbilderna precis som snabbstarten, och laddar sedan upp `compose.yaml`, `env.example`, `QUICKSTART.md` och `docmirror-demo.tar.gz` och lägger till `## Avbilder` i anteckningarna. Till sist kontrolleras att avbilderna går att hämta anonymt (varning annars).

**Före en release:** höj versionen i `[workspace.package]`, i `Cargo.lock` (`cargo update --workspace`) och i alla `ghcr.io/mikael-gustavsson/…:<version>` i `deploy/compose.yaml`. Steg k och arbetsflödet stoppar annars.

Första gången ett paket publiceras kan det bli privat. Då ändras synligheten för hand: GitHub → Packages → paketet → Package settings → Change visibility → Public. Beslut: [0121](../beslut/0121-leverans-ghcr-och-fristaende-compose.md).
