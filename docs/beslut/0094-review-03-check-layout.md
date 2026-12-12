# 0094 check_layout jämför kanoniska sökvägar

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Granskningsfixar (2026-12-11); regressionstester `review_03_*`; tidigare i `AGENTS.md`.

## Beslut

**`check_layout`** jämför kanoniska sökvägar: närmaste befintliga förfader kanoniseras och resten läggs till lexikalt. Avvisas: `DST` = `SRC`, `DST` i `SRC`, `SRC` i `DST`, `state_dir` i `SRC` eller i (eller =) `DST`, och `SRC` i `state_dir`.

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
