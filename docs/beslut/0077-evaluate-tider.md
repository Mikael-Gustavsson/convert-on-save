# 0077 evaluate: tider per dokument

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP8; tidigare i `AGENTS.md`.

## Beslut

**Tider:** `pipeline::Summary::documents` (ny, `#[serde(skip)]`, syns inte i sammanfattningsraden) har en `DocResult` per konverterat dokument med `elapsed_secs` mätt i uppgiften (konvertering, bildflöde, skrivning). Aldrig i index eller `.md`. Per filtyp redovisas filer/s, sidor/s och bilder/s per arbetare (summa av dokumenttider); totalt väggtid. Oförändrade filer konverteras inte och saknar tid; rapporten säger det (`--force` eller tomt `DST` ger fullständiga tider).

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
