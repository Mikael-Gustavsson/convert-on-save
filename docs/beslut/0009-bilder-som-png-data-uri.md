# 0009 Bilder från docling-rs kommer som PNG-data-URI:er

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Steg 0 (`docs/steg0-*.md`); tidigare i `AGENTS.md`.

## Beslut

**Bilder från docling-rs:** kommer bara som PNG-data-URI:er (`images=embedded`; `referenced` stöds inte). `docmirror` avkodar dem. PNG räknas som "det format Docling levererar"; JPEG i DOCX omkodas av Docling till PNG, vilket accepteras (originalet hämtas inte ur DOCX-zippen).

## Motivering

`referenced` stöds inte av docling-rs.

## Konsekvenser

JPEG i DOCX blir PNG; originalet hämtas inte ur zippen.
