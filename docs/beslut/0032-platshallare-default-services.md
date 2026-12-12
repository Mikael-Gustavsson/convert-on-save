# 0032 Platshållare för native och VLM i cli::default_services

- **Datum:** 2026-12-10
- **Status:** Ersatt av [0046](0046-omkonverteringsregel.md)
- **Källa:** Implementationsval i WP4; tidigare i `AGENTS.md`.

## Beslut

**Platshållaren i `cli::default_services`:** native och VLM var `UnsupportedConverter` med orsaken `docling-klient saknas (WP5)`. Löst i WP5 med en allmän omkonverteringsregel (se nedan), inte med strängjämförelse.

## Motivering

Docling-klienten fanns inte före WP5.

## Konsekvenser

Se beslutet ovan.
