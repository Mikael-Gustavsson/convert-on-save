# 0025 Kodning av länkar och source_url

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP3; tidigare i `AGENTS.md`.

## Beslut

**Länkkodning:** relativa asset-länkar procentkodar mellanslag, `()<>[]%#?\"'` och styrtecken men lämnar å/ä/ö som UTF-8 (läsbart, renderare klarar det). `source_url` kodar all icke-ASCII som UTF-8-byte (`%C3%B6`) och används exakt som på disk (ingen NFC); redan kodade `%XX` i basen lämnas.

## Motivering

Läsbara länkar; exakta källadresser.

## Konsekvenser

Se beslutet ovan.
