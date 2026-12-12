# 0088 evaluate --report-label

- **Datum:** 2026-12-10/11
- **Status:** Gällande
- **Källa:** Implementationsval i WP9; tidigare i `AGENTS.md`.

## Beslut

**`evaluate --report-label LABEL`:** rapporten heter `eval-<datum>-<etikett>.md` med bildkatalogen `eval-<datum>-<etikett>/` (krock: `-<HHMMSS>` som tidigare). Etiketten är 1–40 tecken ur `A-Za-z0-9._-` utan inledande punkt. Därmed är rapporterna i `reports/` oredigerad utdata från release-kontrollen; den handredigerade mockrapporten (omdöpt bildkatalog) är borttagen. Datumet i containern var 2026-12-10, så filerna heter `eval-2026-12-10-cpu.md` och `eval-2026-12-10-mock.md`.

## Motivering

Rapporterna i `reports/` ska vara oredigerad utdata.

## Konsekvenser

Se beslutet ovan.
