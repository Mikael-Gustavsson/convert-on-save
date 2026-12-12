# 0035 Källradens format

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP4; tidigare i `AGENTS.md`.

## Beslut

**Källraden** har länkmålet inom `<…>` (`[namn](<url>)`), så att reserven `source_path` med mellanslag också blir en giltig länk; `<`/`>` i den kodas. Länktexten escapar bara `\ [ ]` så att filnamnet förblir sökbart. Saknade antal utelämnas; `1 sida`/`1 bild` i singular.

## Motivering

Länken ska vara giltig även med mellanslag; filnamnet ska vara sökbart.

## Konsekvenser

Se beslutet ovan.
