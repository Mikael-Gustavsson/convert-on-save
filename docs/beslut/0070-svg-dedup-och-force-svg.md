# 0070 Dedup av SVG och --force-svg

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP7; tidigare i `AGENTS.md`.

## Beslut

**Dedup och `--force-svg`:** `(image_sha256, svg_params)` mot index och det som skapats under körningen (`RunAssets` har nu separata tabeller för raster och vektor, `is_new` och `find_vector_by_image`). Ett `vector_failed`-raster vars post har samma `svg_params` (sätts bara när modellsvaret var ogiltigt, inte vid transportfel) försöks **inte** igen; transportfel försöks igen nästa gång dokumentet konverteras. `--force-svg` hoppar över dedup mot indexet (men inte mot det som genererats i samma körning) och **innebär omkonvertering av alla dokument** (som `--force`), eftersom SVG:er bara skapas när dokumentet konverteras. Id:t för ett befintligt vektorasset för samma bild behålls (`--force-svg`, ändrade `svg_params`, saknad fil), filen skrivs om på samma sökväg. Lås per bild-SHA i processorn, så att samma diagram i två dokument bara skickas en gång. Foton och `--no-svg` går direkt till `RasterProcessor` (med `kind` satt).

## Motivering

Samma diagram ska bara vektoriseras en gång.

## Konsekvenser

Se beslutet ovan.
