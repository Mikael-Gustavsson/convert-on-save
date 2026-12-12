# 0104 Markörlik text i innehållet neutraliseras

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Granskningsfixar (2026-12-11); regressionstester `review_13_*`; tidigare i `AGENTS.md`.

## Beslut

**Markörlik text i innehållet** (`<!-- docmirror:`, `<!-- /docmirror:`) skrivs som `&lt;!-- …` (`writer::neutralize_markers`). Det gäller stycken, rubriker, listor, tabellceller, kod, bildtexter och bildtextblock.

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
