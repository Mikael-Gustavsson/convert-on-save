# 0105 Storleksgränser

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Granskningsfixar (2026-12-11); regressionstester `review_14_*`; tidigare i `AGENTS.md`.

## Beslut

**Storleksgränser:**

- `max_file_size` (512 MiB): större källfiler blir `unsupported` med orsaken "filen är större än max_file_size". Höjs gränsen konverteras de.
- `docling.max_response_bytes` (256 MiB).
- svg-worker-svar: högst 8 MiB + `svg.max_svg_bytes`, annars ogiltigt modellsvar.
- Svar läses i bitar med gräns (`http::read_body_limited`). Begäranskroppar delas som `bytes::Bytes` mellan omförsöken, och TIFF-uppdelning körs i `spawn_blocking`.
- Ny direkt beroende: `bytes` (fanns redan i trädet via reqwest/hyper).

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
