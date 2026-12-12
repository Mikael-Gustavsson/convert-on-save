# 0021 Modulen fsio för atomisk skrivning

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP3; tidigare i `AGENTS.md`.

## Beslut

**Ny modul `fsio`:** atomisk skrivning (`.docmirror-tmp-<16 hex>` i målkatalogen, `fsync`, `rename`, `fsync` av katalogen), städning av temporärfiler, SHA-256. Används av `index` nu och `writer` i WP4.

## Motivering

En gemensam implementation för index och writer.

## Konsekvenser

Se beslutet ovan.
