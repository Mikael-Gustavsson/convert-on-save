# 0031 Inkrementell körning

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP4; tidigare i `AGENTS.md`.

## Beslut

**Inkrementellt:** storlek + mtime (sekundupplösning, RFC 3339) är snabb väg. Vid avvikelse jämförs SHA-256; är innehållet oförändrat uppdateras bara `source_mtime`/`source_size` i `doc`-posten (frontmatter i `.md` behåller den gamla mtime), så att nästa körning tar snabba vägen. Dokument med status `failed` försöks alltid igen; `unsupported` gör det inte.

## Motivering

Snabb väg för oförändrade filer utan att missa ändringar.

## Konsekvenser

Se beslutet ovan.
