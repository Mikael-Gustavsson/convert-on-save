# 0114 watch ersätter den nattliga timern

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Beslut WP11 (underlag `docs/utredning-bevakning.md`); tidigare i `AGENTS.md`.

## Beslut

**`watch` ersätter den nattliga timern** och gör själv en fullständig avstämning med SHA-256 (`RunOptions::verify_hashes`), varje dag vid `full_reconcile_at` lokal tid eller var `full_reconcile_interval_secs`. Tidszonen kommer ur `TZ`. Det kan vara en POSIX-sträng (det enda som fungerar i `FROM scratch`, compose sätter `WATCH_TZ` som standard till `CET-1CEST,M3.5.0,M10.5.0/3`), en zoneinfo-fil eller `/etc/localtime`. Annars används UTC med en varning. Vid omställning till sommartid gäller normaltid, och vid dubbeltimmen den första.

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
