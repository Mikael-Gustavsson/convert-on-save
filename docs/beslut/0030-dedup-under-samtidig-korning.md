# 0030 Dedup av bilder under samtidig körning

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP4; tidigare i `AGENTS.md`.

## Beslut

**Dedup under samtidig körning:** `AssetLookup::remember` returnerar det gällande assetet för en bild-SHA; förlorar en uppgift kapplöpningen tar den bort sin egen fil och länkar till vinnarens. Ett återanvänt asset vars fil saknas skrivs om på samma sökväg.

## Motivering

Samtidiga uppgifter kan hitta samma bild.

## Konsekvenser

Se beslutet ovan.
