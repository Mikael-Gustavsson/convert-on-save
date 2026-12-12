# 0049 Lägesmarkörer och antal per format

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP5; tidigare i `AGENTS.md`.

## Beslut

**Lägen:** `prov[0].page_no` → `page=` (PDF, TIFF) eller `slide=` (PPTX), XLSX → `sheet=` från grupper med etiketten `sheet`; DOCX/HTML/MD/CSV får inga markörer även om Docling skulle ge proveniens. Antal: `pages` för PDF/TIFF, `slides` för PPTX, `sheets` för XLSX; fristående enkelbilder får inget antal.

## Motivering

Följer utdatakontraktet (invariant 8).

## Konsekvenser

Se beslutet ovan.
