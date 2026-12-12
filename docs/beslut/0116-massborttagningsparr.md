# 0116 Spärr mot massborttagning i watch

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Beslut WP11 (underlag `docs/utredning-bevakning.md`); tidigare i `AGENTS.md`.

## Beslut

**Spärr mot massborttagning** (`pipeline::DeleteGuard`, bara i `watch`): borttagningar av försvunna källor hoppas över när de är fler än `max(max_delete_floor, max_delete_ratio × antal doc-poster)`, eller när källan är tom men indexet inte är det, till exempel en montering som försvann. Undantagna filer tas fortfarande bort. Orsaken står i `Summary::delete_guard` och i statusfilen. `convert --prune` är oförändrat.

## Motivering

En försvunnen montering får inte tömma `DST`.

## Konsekvenser

Se beslutet ovan.
