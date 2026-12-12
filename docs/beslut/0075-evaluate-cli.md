# 0075 evaluate: kommandoradsgränssnitt

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP8; tidigare i `AGENTS.md`.

## Beslut

**CLI:** `evaluate SRC DST [--questions F] [--report-dir D] [--models 500m,2b] [--backends rs,py] [--no-convert] [--force] [--force-svg] [--prune] [--note T]… [--fail-under R]` plus samma överstyrningar som `convert`. `SRC`/`DST` är positionella (som `convert`). `--questions` utan värde: `/config/questions.jsonl` om den finns (monteras med `-v`, frågorna ligger inte i runtime-avbilden), annars hoppas testet över. `--report-dir` standard `<state_dir>/reports`; får inte ligga i `DST` eller `SRC` (kontrolleras innan något skapas).

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
