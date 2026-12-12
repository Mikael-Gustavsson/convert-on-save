# 0081 evaluate: statistik ur DST

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP8; tidigare i `AGENTS.md`.

## Beslut

**Statistik** kommer ur `DST` (index + `.md`), inte ur körningens sammanfattning, så att `--no-convert` ger samma tabeller: status per dokument, per bildklass assets/SVG ok/`vector_failed`/raster utan försök, andel lyckade = ok/(ok+`vector_failed`), median/max SVG-storlek, återanvändning = 1 − unika/referenser (plus nya/återanvända i körningen). Iakttagelser: tabeller, markörer, bildtextblock, antal å/ä/ö, misstänkt kodning (`Ã¥`-mönster, U+FFFD, kombinerande tecken) per dokument, och om sökord med å/ä/ö står ordagrant i förväntad källa; rubriker för manuella iakttagelser (tabeller, formler, svensk text, flerkolumnslayout).

## Motivering

`--no-convert` ska ge samma tabeller.

## Konsekvenser

Se beslutet ovan.
