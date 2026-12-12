# 0087 Underkommandot docmirror check

- **Datum:** 2026-12-10/11
- **Status:** Gällande
- **Källa:** Implementationsval i WP9; tidigare i `AGENTS.md`.

## Beslut

**`docmirror check DST`** (nytt underkommando): `invariants::check` i runtime-avbilden, JSON-rad `{"check":{"dst","ok","violations"}}` (eller text), slutkod 1 vid brott eller om `DST` inte går att läsa. Behövs eftersom avbilden saknar skal och testerna kräver verktygskedjan. Ersätter inte `check_dst_from_env` (frågekontrollen finns kvar som test).

## Motivering

Avbilden saknar skal och testerna kräver verktygskedjan.

## Konsekvenser

Se beslutet ovan.
