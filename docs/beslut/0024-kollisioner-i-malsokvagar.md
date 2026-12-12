# 0024 Kollisioner i målsökvägar

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP3; tidigare i `AGENTS.md`.

## Beslut

**Kollisioner:** jämförelsenyckel = NFC och, med `case_insensitive_target`, Unicode `to_lowercase`. Den första i bytevis sorterad ordning behåller namnet; suffix delas ut i ett andra pass så att ett suffixnamn aldrig tar en senare fils oförändrade namn. Även fil mot katalog räknas (källfilen `a` mot katalogen `a.md/`). Kolliderande dokument får fältet `collides_with` (källsökvägen som behöll namnet) i `doc`-posten. Reserverade namn i `SRC`-roten jämförs på samma sätt (`_Assets` avbryter när `case_insensitive_target = true`).

## Motivering

Deterministiska namn som aldrig tar en annan fils namn.

## Konsekvenser

Se beslutet ovan.
