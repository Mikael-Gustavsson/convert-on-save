# 0115 watch: schemaläggaren

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Beslut WP11 (underlag `docs/utredning-bevakning.md`); tidigare i `AGENTS.md`.

## Beslut

**Schemaläggaren** (`watch::scheduler`) är en ren tillståndsmaskin: polltimer, händelser, uppskjutna filer och full avstämning. Utlösare som kommer under en pass slås ihop till en pass. Filer som är yngre än `settle_secs` skjuts upp (`RunOptions::min_age`, `Summary::deferred`) och räknas inte som försvunna. Ny pass sker när den yngsta är gammal nog.

## Motivering

Ren tillståndsmaskin går att testa utan tid och filsystem.

## Konsekvenser

Se beslutet ovan.
