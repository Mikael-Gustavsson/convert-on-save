# Release

Purpose: how a release is checked and made. The script's details are in [scripts/AGENTS.md](../../scripts/AGENTS.md).

Release check (PRD section 10). It runs **on GitHub** ([decision 0124](../beslut/0124-release-kontroll-pa-github.md)): the workflow `.github/workflows/release-check.yml` runs `scripts/release-check.sh --watch --prebuilt` on every push to `main` that changes more than documentation, and on demand. The workflow builds `lint`, `test`, `runtime` and `mock-openai` itself with the GitHub build cache that `ci.yml` also uses, so step c only checks the images ([decision 0125](../beslut/0125-release-kontroll-med-byggcache.md)). The summary is in the run's job summary and in the artifact `release-check` (summary and logs per step).

```sh
gh workflow run release-check.yml [-f ref=<branch or sha>]     # on demand
scripts/release-gate.sh [<commit>]    # is there a green run for the commit, or for one that differs only in documentation?
```

A release is allowed only when `scripts/release-gate.sh` passes for the tag's commit. The release agent checks it before tagging, and the release workflow checks it again before it publishes anything. Documentation means the same paths that the workflow ignores: `docs/`, `examples/`, `*.md` and `.github/ISSUE_TEMPLATE/`.

The same script runs locally, for example before pushing, and for the steps that need hardware GitHub does not have (g, h, i):

```sh
scripts/release-check.sh [--allow-dirty] [--gpu] [--cpu-models] [--watch] [--with-svg-worker] [--prebuilt] [--update-reports] [--keep] [--verbose]
# summary: <tmp>/release-check-summary.md, logs: <tmp>/logs/<step>.log
```

## Steps in the release check

| Step | Contents | Flag |
|---|---|---|
| a git | clean working copy, `Cargo.lock` checked in | `--allow-dirty` only gives a warning |
| b compose | `config -q` for all profiles and combinations | |
| c build | `lint`, `test`, `runtime` (`docmirror:release`), `mock-openai`; the image without a shell | `--prebuilt`: builds nothing, checks the images the caller built |
| d itest | `docling_live` (dev), `vlm_mock_live`/`svg_mock_live` (mock) | |
| e e2e-cpu | the corpus, `evaluate --fail-under 1.0`, second run 0, `--force`, `docmirror check` | |
| f e2e-mock | `MOCK_SVG=ok` (`--fail-under 0.9`) and `MOCK_SVG=broken` | |
| g svg-worker | build `docker/svg-worker.Dockerfile` | `--with-svg-worker` |
| h gpu | `gpu_live_granite`, `gpu_live_svg`, `gpu_live_sleep` (the services with `MODEL_GATE=vllm-sleep`); without a GPU `skipped (no GPU)` | `--gpu` |
| i cpu-models | `cpu-vlm` with real Granite 500M on CPU | `--cpu-models` |
| j watch | `docmirror-watch-live` + `watch_mock_live` (inotify and polling) | `--watch` |
| k deploy | the standalone stack: `deploy/compose.yaml` + `env.example` in an empty directory with the image from c; the tags = the version, `config` for all modes, `up -d` healthy, `check`, search, second run 0; for `deploy/compose.gpu.yaml` the version references and `config` for all modes | |

## The release agent

`.claude/agents/release.md` releases only when the check is green: version from `[workspace.package]`, tag `v<version>` that must not already exist, `CHANGELOG.md` entry, annotated tag and `gh release create --verify-tag`, waits for the `release.yml` workflow and checks that the files exist and that the images can be pulled anonymously. The release notes and `CHANGELOG.md` are written in English (Keep a Changelog, with the sections Added/Changed/Fixed/Known limitations). Known limitations in the release notes are taken from [docs/oppna-fragor.md](../oppna-fragor.md).

## Decisions

[0084](../beslut/0084-release-check-skript.md), [0085](../beslut/0085-runtime-utan-skal.md), [0086](../beslut/0086-gpu-detektering.md), [0090](../beslut/0090-release-agenten.md), [0091](../beslut/0091-readme-och-changelog.md), [0111](../beslut/0111-release-check-cpu-models.md), [0088](../beslut/0088-evaluate-report-label.md), [0083](../beslut/0083-reports-i-repot.md), [0121](../beslut/0121-leverans-ghcr-och-fristaende-compose.md). Results: [docs/resultat.md](../resultat.md).

## Publishing (ghcr.io and the release files)

`.github/workflows/release.yml` starts when a GitHub release is published (or `gh workflow run release.yml -f tag=v<version>`):

1. **version**: the tag = `[workspace.package]` = the tags in `deploy/compose.yaml`.
2. **images**: builds `runtime` from `docker/docmirror.Dockerfile`, `docker/granite-cpu.Dockerfile` and `docker/svg-cpu.Dockerfile` for `linux/amd64` and publishes `ghcr.io/mikael-gustavsson/{docmirror,docmirror-granite-cpu,docmirror-svg-cpu}` with the tags `<version>`, `<major>.<minor>` and `latest`.
3. **assets**: writes the digests into copies of `deploy/compose.yaml` and `deploy/compose.gpu.yaml`, packs the test corpus as `docmirror-demo.tar.gz` (`demo/`), smoke-tests the stack with the published images exactly like the quick start, checks `config` of the GPU file for all modes (no GPU in Actions), and then uploads `compose.yaml`, `env.example`, `QUICKSTART.md`, `docmirror-demo.tar.gz`, `compose.gpu.yaml`, `env.gpu.example` and `GPU.md` and appends `## Images` to the notes. Finally it checks that the images can be pulled anonymously (warning otherwise).

**Before a release:** bump the version in `[workspace.package]`, in `Cargo.lock` (`cargo update --workspace`) and in all `ghcr.io/mikael-gustavsson/…:<version>` in `deploy/compose.yaml`, and the three version references in `deploy/compose.gpu.yaml` (`docmirror:<version>`, `.git#v<version>:docker`, `docmirror-svg-gpu:<version>`; [0123](../beslut/0123-gpu-compose-for-anvandare.md)). Otherwise step k and the workflow stop.

The first time a package is published it may become private. The visibility is then changed by hand: GitHub → Packages → the package → Package settings → Change visibility → Public. Decision: [0121](../beslut/0121-leverans-ghcr-och-fristaende-compose.md).
