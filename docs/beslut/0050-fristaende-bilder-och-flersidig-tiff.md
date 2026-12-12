# 0050 Fristående bilder och flersidig TIFF

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP5; tidigare i `AGENTS.md`.

## Beslut

**Fristående bilder:** ett enda bildblock med källfilens egna byte och all OCR-text (`texts[]`, bildbeskrivningar, tabellrader) som bildtext; inga stycken. Kan Docling inte läsa bilden (t.ex. 422 för ett format) blir dokumentet `partial` med bilden kvar; anslutningsfel ger `failed`. **Flersidig TIFF** delas upp i `docmirror` (`images::multipage`): varje sida skickas som PNG, och `.md` får `page=N` + ett bildblock per sida med sidans PNG som asset (spec: "varje sida blir en egen asset"). En TIFF med en sida, eller en som inte går att avkoda (t.ex. JPEG-i-TIFF, palett), skickas hel och behåller sitt format.

## Motivering

Specen: varje sida blir en egen asset.

## Konsekvenser

Se beslutet ovan.
