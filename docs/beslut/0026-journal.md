# 0026 Journalen

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP3; tidigare i `AGENTS.md`.

## Beslut

**Journal:** `fsync` per `append`/`append_batch` (en batch per dokument rekommenderas). Operationer valideras mot minnesbilden innan de journalförs. Återuppspelning är idempotent ("senaste vinner"), eftersom ett avbrott mellan snapshot och trunkering spelar upp journalen ovanpå en snapshot som redan har ändringarna. En otolkbar sista rad ignoreras med varning och tas bort när journalen öppnas; en otolkbar rad mitt i är ett fel.

## Motivering

Avbrott får inte förlora eller förstöra ändringar.

## Konsekvenser

Se beslutet ovan.
