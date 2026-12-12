# 0071 Alt-text och bildtextblock i writer

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP7; tidigare i `AGENTS.md`.

## Beslut

**Writer:** alt-text = bildtexten, annars `Bild N` (N = bildens ordningsnummer bland bildblocken i dokumentet, överhoppade inräknade), aldrig filnamnet. Bildtextblocket: en rad per OCR-rad, tomma rader bort, lösa `|` i radens början och slut tas bort (`| Styrgrupp` → `Styrgrupp`); `|` inne i raden lämnas. Formatet för blocket är oförändrat (ingen schemahöjning).

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
