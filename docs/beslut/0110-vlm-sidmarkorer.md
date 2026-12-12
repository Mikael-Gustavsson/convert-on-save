# 0110 Sidmarkörer på VLM-vägen

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Beslut WP10 (underlag `docs/steg0-cpu-runners.md`); tidigare i `AGENTS.md`.

## Beslut

**Sidmarkörer på VLM-vägen (fel 6.1 i `docs/steg0-cpu-runners.md`):** docling-rs VLM-väg ger tom `prov`, så dokumentet fick bara en markör. Docling-klienten konverterar nu en PDF sida för sida (`pages=N-N`, parallellt inom samtidighetsgränsen) när sidantalet från native-vägen är större än 1, tar bort modellens egna `<location>`-markörer och sätter `page=N`. En enkel sida får `page=1`. Saknar svaret markörer trots flera sidor görs samma uppdelning. Misslyckas en sida blir dokumentet `partial` ("VLM-vägen gav inte alla sidor: sida N …"), transportfel ger `Unavailable` (`needs_retry`). `mock-openai` svarar med `<location value="N"/>` i sitt DocLang. Regressionstest `wp10_vlm_page_markers`.

## Motivering

docling-rs VLM-väg ger tom `prov`.

## Konsekvenser

Se beslutet ovan.
