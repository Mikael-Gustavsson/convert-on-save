# 0036 Bilder som inte lagras

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP4; tidigare i `AGENTS.md`.

## Beslut

**Bilder som inte lagras** skrivs som `<!-- docmirror:image-skipped <orsak> -->` eller `<!-- docmirror:image-failed <orsak> -->`, följt av bildtext och OCR-text som vanliga rader (utan `image-text`-block, som kräver ett id). Ett misslyckat bildsteg ger dokumentstatus `partial`.

## Motivering

Bildtexten ska vara sökbar även utan asset.

## Konsekvenser

Se beslutet ovan.
