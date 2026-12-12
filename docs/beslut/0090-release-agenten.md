# 0090 Release-agenten

- **Datum:** 2026-12-10/11
- **Status:** Gällande
- **Källa:** Implementationsval i WP9; tidigare i `AGENTS.md`.

## Beslut

**Release-agenten** (`.claude/agents/release.md`): släpper bara när release-kontrollen är grön, version ur `[workspace.package]`, tagg `v<version>` får inte finnas, `CHANGELOG.md`-post genereras ur `git log` per arbetspaket om den saknas (egen commit som måste gå igenom pre-commit-hooken), annoterad tagg, `gh release create --verify-tag` med ändringar, testresultat, kända begränsningar och länkar till rapporterna; HTTPS-remoten med gh:s credential helper, aldrig force-push, omskrivning eller `--no-verify`.

## Motivering

Se beslutet ovan.

## Konsekvenser

Se [docs/utveckling/release.md](../utveckling/release.md).
