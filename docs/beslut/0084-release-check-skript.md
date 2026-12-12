# 0084 scripts/release-check.sh

- **Datum:** 2026-12-10/11
- **Status:** Gällande
- **Källa:** Implementationsval i WP9; tidigare i `AGENTS.md`.

## Beslut

**`scripts/release-check.sh`** (POSIX sh; Git Bash och Linux; kräver bara docker, compose och git): steg a–h enligt skripthuvudet, stannar vid första fel, sammanfattning till `<tmp>/release-check-summary.md` (sökvägen skrivs ut), loggar per steg i `<tmp>/logs/`. Allt körs i ett eget compose-projekt `docmirror-rc-<pid>` med ett genererat överlägg (`<tmp>/compose.release.yaml`): `docmirror-cpu`/`docmirror-mock` använder `docmirror:release` och mockarna `docmirror-mock-openai:release` från steg c (användarens `:local`-taggar rörs inte), `/state` och `/reports` är bind-monteringar i temp, och `cargo-registry`/`cargo-target` är de befintliga volymerna `docmirror_cargo-*` (`external`), så att `itest` inte kompilerar från noll. `trap` kör `down -v --remove-orphans` och tar bort arbetskatalogen; kvar blir sammanfattning, loggar och rapporter. På Linux körs `docmirror` som anroparens uid:gid (annars går utdata i temp inte att ta bort utan root); i Git Bash sätts `MSYS_NO_PATHCONV=1` och värdsökvägar går genom `cygpath -m`. `--update-reports` kopierar de genererade rapporterna till `reports/`.

## Motivering

Se beslutet ovan.

## Konsekvenser

Se [scripts/AGENTS.md](../../scripts/AGENTS.md).
