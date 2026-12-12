# 0010 OCR med Tesseract och swe

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Steg 0 (`docs/steg0-*.md`); tidigare i `AGENTS.md`.

## Beslut

**OCR:** standard `ocr_engine = "tesseract"`, `ocr_lang = "swe"`, eftersom den inbyggda PP-OCR bara stöder `en`/`ch` och tappar svenska diakritiska tecken på isolerade tecken. Sätts både i `config.toml` och som serverstandard (`DOCLING_RS_OCR_ENGINE`/`_LANG`) i compose.

## Motivering

PP-OCR stöder bara `en`/`ch`.

## Konsekvenser

Sätts både i `config.toml` och i compose.
