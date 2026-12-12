# 0014 En docmirror-tjänst per compose-profil

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP1; tidigare i `AGENTS.md`.

## Beslut

**En `docmirror`-tjänst per profil** (`docmirror`, `docmirror-cpu`, `docmirror-py`, samma avbild) så att `--no-vlm`/`--no-svg` blir implicita i `cpu` via miljövariabler. Compose kan inte variera miljö per profil för en och samma tjänst.

## Motivering

Compose kan inte variera miljö per profil för en tjänst.

## Konsekvenser

`--no-vlm`/`--no-svg` blir implicita via miljövariabler.
