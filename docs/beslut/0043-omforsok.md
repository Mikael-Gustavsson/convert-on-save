# 0043 Omförsök och backoff i HTTP-lagret

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP5; tidigare i `AGENTS.md`.

## Beslut

**Omförsök:** anslutningsfel och HTTP 429/502/503/504 försöks om (högst `http.max_retries`, exponentiell backoff `backoff_initial_ms`…`backoff_max_ms`, `Retry-After` i sekunder respekteras upp till taket). **Avvikelse från "5xx":** HTTP 500 försöks inte om, eftersom docling-rs svarar 500 när själva konverteringen misslyckas (OpenAPI: "Conversion failed") och samma fil ger samma fel. En tidsgräns (`docling.timeout_secs`) försöks inte heller om. Semaforen (`docling.max_concurrency`) hålls per försök, inte under backoff.

## Motivering

Samma fil ger samma fel vid HTTP 500 från docling-rs.

## Konsekvenser

Se beslutet ovan.
