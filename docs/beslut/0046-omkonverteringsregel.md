# 0046 Omkonverteringsregel för unsupported utan backend

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP5; tidigare i `AGENTS.md`.

## Beslut

**Omkonverteringsregel (ersätter WP4:s platshållare):** ett dokument med status `unsupported` **och utan `backend`** i `doc`-posten (ingen riktig konverterare har försökt) konverteras om när routern nu väljer en väg vars konverterare är tillgänglig (`Converter::available()`, `false` för `UnsupportedConverter`). Dokument som Docling avvisat (t.ex. 422) får `backend` satt och konverteras bara om vid ändrad källa eller `--force`, så att de inte försöks varje körning.

## Motivering

Ersätter WP4:s platshållare utan strängjämförelse.

## Konsekvenser

Se beslutet ovan.
