# 0048 Mappning DoclingDocument → mellanmodellen

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP5; tidigare i `AGENTS.md`.

## Beslut

**Mappningen (`clients::docling::mapper`):** `title` → H1, `section_header` nivå *n* → H*n*+1 (som Doclings egen Markdown), `list`/`ordered_list` → en lista per grupp (nästlade plattas ut), `inline` → ett stycke, `code` → kod, övriga textetiketter (inkl. `footnote`, `formula`) → stycke. `caption` som en bild/tabell pekar på blir bildtext (bild) eller stycke före tabellen och upprepas inte. Innehållslagret `furniture` hoppas alltid över (HTML-titeln står annars två gånger); `page_header`/`page_footer` hoppas över med `docling.skip_page_furniture = true` (ny nyckel, standard). Bildtext = `meta.description.text`, annars texten i bildens barn. Tabellens första rad är rubrikrad om någon cell har `column_header`.

## Motivering

Som Doclings egen Markdown, utan dubbletter.

## Konsekvenser

Se [crates/docmirror/docs/docling-klient.md](../../crates/docmirror/docs/docling-klient.md).
