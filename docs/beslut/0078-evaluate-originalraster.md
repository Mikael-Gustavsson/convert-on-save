# 0078 evaluate: originalraster sida vid sida

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP8; tidigare i `AGENTS.md`.

## Beslut

**Originalraster för sida vid sida:** `evaluate::Recorder` kapslar in bildflödet (`ImageProcessor`) och sparar byten för varje bild som blev ett vektorasset; inga ändringar i pipelinen eller `DST`. Originalet skrivs oförändrat (PNG/JPEG/GIF/WebP) eller omkodat till PNG (TIFF/BMP), SVG:n renderas med `resvg` till originalets storlek (bredd × höjd ur asset-posten, proportionerna behålls). Med `--no-convert` finns inget original (anmärkning i rapporten).

## Motivering

Inga ändringar i pipelinen eller `DST`.

## Konsekvenser

Se beslutet ovan.
