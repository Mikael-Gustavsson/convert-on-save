# 0058 Fristående bilder går alltid native med OCR

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP6; tidigare i `AGENTS.md`.

## Beslut

**Fristående bilder går alltid native med OCR** (avvikelse från specens "bilder som innehåller text via VLM"): Tesseract `swe` är verifierad på svenska, Granite Docling V2 saknar svenska i modellkortet, och bildflödet behöver ändå bildens egna byte. Kan prövas igen efter utvärderingen på GPU.

## Motivering

Tesseract `swe` är verifierad; Granite saknar svenska.

## Konsekvenser

Avvikelse från specen; prövas igen efter GPU-utvärderingen.
