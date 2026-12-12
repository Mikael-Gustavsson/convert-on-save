# 0034 Borttagning av utdata

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP4; tidigare i `AGENTS.md`.

## Beslut

**Borttagning:** undantagna källor (`exclude`, markörfil) tas alltid bort: `doc`-post först (journal), sedan `.md` och tomma speglade kataloger, och assets som bara de använde. `--prune` tar bort försvunna källor och alla assets utan referenser. Asset-poster vars fil saknas och som inte refereras tas alltid bort. En `.md` utan post tas bort med `--prune` eller om den hör till en undantagen sökväg; annars skrivs den över om den är ett planerat mål.

## Motivering

Undantagna källor får aldrig ligga kvar; försvunna källor tas bara bort på begäran.

## Konsekvenser

Se beslutet ovan.
