# 0079 Sök- och spårbarhetstestet

- **Datum:** 2026-12-10
- **Status:** Gällande (ersätter [0062](0062-testhjalp-fragekontroll.md))
- **Källa:** Implementationsval i WP8; tidigare i `AGENTS.md`.

## Beslut

**Sök- och spårbarhetstestet** (`evaluate::questions`) ersätter testhjälpen i `tests/common` (som nu är ett skal): sökorden matchas **skiftlägesokänsligt** (NFC, `to_lowercase`) och bokstavligt, alla på samma rad, i **alla** `.md` i `DST` (utom `_assets/`, frontmatter söks inte); träffen löses upp med `source_path`/`source_url` ur frontmatter och närmaste `docmirror:loc` ovanför. Utfall: träff (någon träff med rätt källa och läge), `sökord saknas` (även "inte på samma rad"), `fel källa`, `fel läge`. Citering: `<source_url eller source_path> (sida N | bild N | blad "X" | del "X")`.

## Motivering

En implementation för evaluate och testerna.

## Konsekvenser

Se beslutet ovan.
