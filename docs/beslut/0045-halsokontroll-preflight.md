# 0045 Hälsokontroll före första skrivningen (preflight)

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP5; tidigare i `AGENTS.md`.

## Beslut

**Hälsokontroll:** `Converter::preflight` körs efter crawl och beslut men innan något skrivs, bara om någon fil ska till en riktig konverterare (en körning utan ändringar kräver inte Docling). `rs`: `GET /ready` (503 under uppvärmning försöks om), `py`: `GET /health`. Fel avbryter körningen med kod 1 och ett meddelande om att starta `docling`.

## Motivering

Fail fast; en körning utan ändringar ska inte kräva Docling.

## Konsekvenser

Se beslutet ovan.
