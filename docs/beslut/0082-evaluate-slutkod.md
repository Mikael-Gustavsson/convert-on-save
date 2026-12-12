# 0082 evaluate: slutkoder

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP8; tidigare i `AGENTS.md`.

## Beslut

**Slutkod:** 0 även när frågor missar eller filer blir `failed` (rapporten är resultatet), 1 vid fatalt fel eller om en kombinations `convert` avbröts (rapporten skrivs ändå), **3** när den lägsta träffandelen är under `--fail-under` (eller när `--fail-under` anges utan frågor). Sammanfattning på stdout som `{"evaluate":{"report":…,"hit_rate":…}}`.

## Motivering

Rapporten är resultatet.

## Konsekvenser

Se beslutet ovan.
