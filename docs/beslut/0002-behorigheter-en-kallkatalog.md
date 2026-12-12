# 0002 Behörigheter: en källkatalog, speglat DST, central _assets/

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** `specifikation.md`, avsnittet "Beslut"; tidigare i `AGENTS.md`.

## Beslut

**Behörigheter:** PoC:n körs på **en** icke-känslig källkatalog med enhetliga rättigheter, med separat speglat `DST` och central `_assets/`. `DST` ska ha samma åtkomst som `SRC` (skrivs även in i README). Ett sidecar-läge tas upp senare; `writer` och `index` hålls separerade från val av målplats men koden förbereds inte i övrigt.

## Motivering

PoC:n ska vara enkel; omvärldsanalysens behörighetsfrågor skjuts upp.

## Konsekvenser

`DST` ska ha samma åtkomst som `SRC` (README). Inget sidecar-läge förbereds.
