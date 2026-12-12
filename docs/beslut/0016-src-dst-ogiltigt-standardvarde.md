# 0016 SRC_PATH/DST_PATH med ogiltigt standardvärde

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP1; tidigare i `AGENTS.md`.

## Beslut

**`SRC_PATH`/`DST_PATH`** har ett medvetet ogiltigt standardvärde i compose i stället för `${VAR:?}`, eftersom compose annars fallerar även för `dev`-profilen.

## Motivering

`${VAR:?}` fallerar även för `dev`.

## Konsekvenser

Se beslutet ovan.
