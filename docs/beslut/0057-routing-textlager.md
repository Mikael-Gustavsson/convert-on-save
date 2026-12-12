# 0057 Routing av skannade PDF:er på textlagret

- **Datum:** 2026-12-10
- **Status:** Gällande (ersätter [0033](0033-omroutning-wp4.md))
- **Källa:** Implementationsval i WP6; tidigare i `AGENTS.md`.

## Beslut

**Routing (ersätter WP4-regeln):** en PDF räknas som skannad när **textlagret** har färre än `vlm.min_chars_per_page` icke-blanka tecken per sida. Text på sidor som Docling OCR:ade (`confidence.pages[n].ocr_score` satt, det vill säga sidan saknade textlager) räknas inte. Skälet: native-vägen gör alltid OCR med Tesseract, så den gamla regeln skickade aldrig en skannad PDF till VLM. Med VLM påslagen går `skannat-avtal.pdf` till VLM; med `--no-vlm` behålls native-resultatet med OCR.

## Motivering

Native-vägen gör alltid OCR, så WP4-regeln skickade aldrig skannat till VLM.

## Konsekvenser

Se beslutet ovan.
