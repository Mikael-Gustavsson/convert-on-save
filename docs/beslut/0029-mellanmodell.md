# 0029 Mellanmodellen (model)

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP4; tidigare i `AGENTS.md`.

## Beslut

**Mellanmodell (`model`)** enligt WP4-beskrivningen, med två avvikelser: bildblocket är `Block::Image(ImageBlock)` (egen struct, så att bilder kan itereras och skickas vidare), och `ProcessedImage` har `asset: Option<AssetRecord>` och `link_target_path: Option<String>` (överhoppade/misslyckade bilder har ingen asset). `model::Route` har `Unsupported`; i index och frontmatter blir den `route: null`.

## Motivering

Bilder ska kunna itereras och skickas vidare; överhoppade bilder saknar asset.

## Konsekvenser

Se beslutet ovan.
