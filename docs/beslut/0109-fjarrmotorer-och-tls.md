# 0109 Fjärrmotorer, API-nycklar och TLS

- **Datum:** 2026-12-11
- **Status:** Gällande (ersätter [0042](0042-tls-tom-rotlista.md))
- **Källa:** Beslut WP10 (underlag `docs/steg0-cpu-runners.md`); tidigare i `AGENTS.md`.

## Beslut

**Fjärrmotorer:** `vlm.api_key`/`svg.api_key` (typen `Secret`: `Debug` och `Serialize` skriver `***`, tom sträng avvisas) sätts bara ur miljön `DOCMIRROR_VLM_API_KEY`/`DOCMIRROR_SVG_API_KEY` och skickas som Bearer till `/v1/models` och chattanropen. Docling får nyckeln via `DOCLING_RS_VLM_API_KEY` (tom tas bort i startskriptet). Nya överstyrningar `--vlm-url`, `--svg-url`, `--svg-timeout-secs` (`DOCMIRROR_VLM_URL`, `DOCMIRROR_SVG_URL`, `DOCMIRROR_SVG_TIMEOUT_SECS`). TLS: rustls med Mozillas rötter inbyggda (ny crate `webpki-roots`, CDLA-Permissive-2.0, tillagd i `about.toml`: reqwest 0.13 har ingen webpki-feature och avbilden `FROM scratch` saknar systemets rotcertifikat), plus `SSL_CERT_FILE` och `http.extra_ca_file` (PEM; fel fil = konfigurationsfel). Testcrates `rcgen` och `tokio-rustls` (bara dev) för https-testerna i `tests/remote.rs`. Rekommenderade tidsgränser på CPU: `docling.vlm_timeout` (`DOCLING_VLM_TIMEOUT`) 600 s för 500M, 1200 s för 2B; `svg.timeout_secs` 7200.

## Motivering

reqwest 0.13 har ingen webpki-feature och avbilden saknar systemets rotcertifikat.

## Konsekvenser

Se beslutet ovan.
