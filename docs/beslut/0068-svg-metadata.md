# 0068 metadata i SVG

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP7; tidigare i `AGENTS.md`.

## Beslut

**`<metadata>`:** direkt efter rotens starttagg, innehållet är en JSON-rad `{"asset":"<id>","tool":"docmirror","version":"<v>"}` (sökbar med `rg <id>`), aldrig källan. `invariants::check` kontrollerar nu att varje `.svg`-asset har sitt id i metadata och är giltig.

## Motivering

Spårbarhet utan att avslöja källan (invariant 14).

## Konsekvenser

Se beslutet ovan.
