# 0097 Borttagning skonar samma fil i annan form

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Granskningsfixar (2026-12-11); regressionstester `review_06_*`; tidigare i `AGENTS.md`.

## Beslut

**Borttagning av gamla `.md` och `.md` utan post** skonar en fil som bara skiljer sig i skiftläge eller Unicode-form från en planerad `.md` (`paths::fold_key`), om den är samma fil (dev+inode; går det inte att avgöra tas den inte bort).

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
