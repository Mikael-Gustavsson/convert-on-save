# 0102 source_mtime med nanosekunder

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Granskningsfixar (2026-12-11); regressionstester `review_11_*`; tidigare i `AGENTS.md`.

## Beslut

**`source_mtime` lagras med nanosekunder** (`format_mtime`). Äldre poster i sekunder faller tillbaka på SHA-256: bara posten uppdateras, `.md` skrivs inte om. Filer med mtime mindre än 2 s före crawlningen (eller i framtiden) kontrolleras alltid med hash.

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
