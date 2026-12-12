# 0005 --force och converted_at

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** `specifikation.md`, avsnittet "Beslut"; tidigare i `AGENTS.md`.

## Beslut

**`--force` och tidsstämpel:** `converted_at` ligger kvar i frontmatter. `--force` skriver alltid om alla `.md`; SVG genereras om bara när `svg_params` ändrats eller med `--force-svg`.

## Motivering

Tidsstämpeln är användbar; SVG är dyrt att generera om.

## Konsekvenser

`--force` ger alltid nya `.md`, inte nya SVG:er.
