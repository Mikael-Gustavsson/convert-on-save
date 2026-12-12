# 0052 Textnormalisering och avstavning

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP5; tidigare i `AGENTS.md`.

## Beslut

**Normalisering (`text`):** ordning: mjuka bindestreck, nollbreddstecken (U+200B–U+200D, U+2060, U+FEFF), ligaturer (`ﬀ ﬁ ﬂ ﬃ ﬄ ﬅ ﬆ`), NFC; för stycken, rubriker och listpunkter därefter ihopslagning av blanktecken till ett mellanslag (hårda mellanslag U+00A0/U+202F/U+2007 lämnas, de skiljer siffergrupper som `2 500`) och avstavning. **Avstavningsregeln:** `<bokstav><gemen>-` + exakt ett blanktecken/en radbrytning + ord som börjar med gemen slås ihop (`doku- ment` → `dokument`), **utom** när nästa ord är `och`, `eller`, `samt`, `respektive`, `resp`, `till`, `som`, `men`, `utan`, `plus` (och engelska `and`, `or`, `to`): svenska hängande bindestreck (`för- och nackdelar`). Ingen ihopslagning före versal/siffra eller efter enbokstavsord (`e- post`). Tabellceller blir en rad (`join_table_cell_lines`; avstängd skrivs `<br>`). Bildtext behåller sina rader.

## Motivering

Sökbar text utan att förstöra svenska hängande bindestreck.

## Konsekvenser

Se [crates/docmirror/docs/textnormalisering.md](../../crates/docmirror/docs/textnormalisering.md).
