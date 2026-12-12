# 0038 Slutkoder för convert

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP4; tidigare i `AGENTS.md`.

## Beslut

**Slutkod:** 0 utan fel, 2 om någon fil fick `failed`, 1 vid fel som avbryter körningen (reserverat namn, `DST` i `SRC`, `state_dir` i `DST`, I/O-fel i `DST`/journal). Sammanfattningen skrivs som en JSON-rad (`{"summary":…}`) eller som text beroende på `--log-format`, och loggas i körloggen.

## Motivering

Drift och skript ska kunna skilja filfel från fatala fel.

## Konsekvenser

Se beslutet ovan.
