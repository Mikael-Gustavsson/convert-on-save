# 0117 watch: drift, loggar, status och slutkoder

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Beslut WP11 (underlag `docs/utredning-bevakning.md`); tidigare i `AGENTS.md`.

## Beslut

**Drift:** en statusrad per pass (`watch pass finished`), daglig logg `<state>/logs/watch-<UTC-datum>.jsonl`, statusfil `watch-status.json` (atomisk, hjärtslag var 30:e s) och `healthcheck --watch`. SIGTERM när `watch` väntar ger slutkod 0. Avbryts en pass skrivs kontrollpunkt och slutkoden blir 130. Tillfälliga fel (källan saknas, crawl, Docling nås inte) räknas i `consecutive_errors` och `watch` fortsätter. Fatala fel stoppar med kod 1. Compose: `restart: unless-stopped`, `init: true`, `stop_grace_period: 90s`.

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
