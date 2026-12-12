# 0056 Modellkontroll före första skrivningen

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP6; tidigare i `AGENTS.md`.

## Beslut

**Modellkontroll (fail fast):** med VLM påslagen gör VLM-konverterarens `preflight` `GET {vlm.url}/models` (`clients::openai`, med omförsök enligt `[http]`), före första skrivningen. Saknas repo-id:t för `--model` avbryts körningen med kod 1 och ett meddelande som säger vilken modell som serveras och att `--model` och `GRANITE_MODEL` ska stämma. Precis som kontrollen av Docling körs den bara när någon fil ska konverteras. `versions` får `vlm_model` och `vlm_model_revision` (den låsta revisionen ur `VlmModel`; vLLM:s `/v1/models` visar ingen revision) för dokument som gick VLM-vägen.

## Motivering

Fel modell ska upptäckas innan något skrivs.

## Konsekvenser

Se beslutet ovan.
