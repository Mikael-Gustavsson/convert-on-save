# 0041 Nya crates i WP5: reqwest, rustls (ring), tiff, png

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP5; tidigare i `AGENTS.md`.

## Beslut

**Nya crates:** `reqwest` 0.13 (`default-features = false`, `rustls-no-provider` + `multipart`) och `rustls` 0.23 med bara `ring`: ingen OpenSSL och ingen `aws-lc-rs` (stort C-bibliotek), så det statiska musl-bygget `FROM scratch` fungerar (runtime-avbilden är 9,7 MB). `ring::default_provider` är markerad som föråldrad (saknar post-kvant-nyckelutbyte); det accepteras eftersom tjänsterna nås med `http://` på det interna nätverket. `tiff` 0.11 (bara `fax`, `lzw`, `deflate`; ingen JPEG-i-TIFF) och `png` 0.18, båda rena Rust, för uppdelning av flersidig TIFF; `image` behövs inte. `wiremock` och `tokio`-funktionen `macros` bara som dev-beroenden (mock av Docling). `tokio` fick `time` (backoff) och `sync` (semafor). Ingen `base64`-crate: data-URI:er avkodas med egen kod (cirka 30 rader).

## Motivering

Statiskt musl-bygge FROM scratch utan OpenSSL och aws-lc-rs.

## Konsekvenser

Se [crates/docmirror/docs/crates.md](../../crates/docmirror/docs/crates.md).
