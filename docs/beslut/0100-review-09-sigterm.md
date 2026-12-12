# 0100 SIGTERM/SIGINT och kontrollpunkt

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Granskningsfixar (2026-12-11); regressionstester `review_09_*`; tidigare i `AGENTS.md`.

## Beslut

**SIGTERM/SIGINT** (tokio-featuren `signal`, som drar in `signal-hook-registry`, MIT/Apache-2.0): inga nya filer schemaläggs och pågående får `shutdown_grace_secs` (60) på sig. Sedan skrivs kontrollpunkt och körningen avslutas med slutkod 130. Vid fatalt fel skrivs kontrollpunkt om det går. Compose har `init: true` och `stop_grace_period: 90s`. Testbart via `pipeline::run_until`.

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
