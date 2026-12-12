# 0113 Crate inotify i stället för notify

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Beslut WP11 (underlag `docs/utredning-bevakning.md`); tidigare i `AGENTS.md`.

## Beslut

**Crate `inotify` 0.11 (ISC, `default-features = false`, bara Linux)** i stället för `notify` (CC0-1.0 finns inte i `about.toml`:s lista och drar in mer än vi behöver). Händelserna läses icke-blockerande i en egen tråd. Bevakningen är rekursiv, nya kataloger läggs till och samma filter som crawlern gäller (`Filters::skips_dir`/`ignores_change`). Vid `IN_Q_OVERFLOW` körs en inkrementell pass direkt. Når vi `max_user_watches` eller fd-gränsen (ENOSPC/EMFILE/ENOMEM) loggas en varning och det blir bara polling. Debounce är `event_debounce_ms` (2000) och skjuts upp högst 5 × debounce.

## Motivering

`notify` har CC0-1.0 (inte tillåten i `about.toml`) och drar in mer.

## Konsekvenser

Se beslutet ovan.
