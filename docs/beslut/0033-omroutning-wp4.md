# 0033 Omroutning av skannade PDF:er (WP4-regeln)

- **Datum:** 2026-12-10
- **Status:** Ersatt av [0057](0057-routing-textlager.md)
- **Källa:** Implementationsval i WP4; tidigare i `AGENTS.md`.

## Beslut

**Omroutning (ändrad i WP6: bara textlagret räknas):** en PDF med färre än 50 icke-blanka tecken per sida på native-vägen går om till VLM när VLM är påslagen; misslyckas VLM behålls native-resultatet med status `partial`. Utan VLM gäller native med OCR (Tesseract `swe`).

## Motivering

Se beslutet ovan.

## Konsekvenser

Regeln skickade aldrig en skannad PDF till VLM eftersom native-vägen alltid gör OCR.
