# 0060 mock-openai utan nya externa crates

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP6; tidigare i `AGENTS.md`.

## Beslut

**`mock-openai`** (ny crate i workspacen, lib + bin): handskriven HTTP/1.1 på tokio (`net`, `io-util`) och `serde_json`, **inga nya externa crates** (hyper/axum behövs inte för en mock: Content-Length/chunked in, `Connection: close` ut, SSE för `stream: true`). Den svarar som vLLM med `GET /v1/models`, `POST /v1/chat/completions` (404 vid fel `model`), `/health` och `/healthz`. Granite-läget ger DocLang med `VLM-MOCK` och svensk text; svg-läget ger `ok`/`broken`/`huge`/`first-broken-then-ok` (trasig första gången per bild, alltså per hash av bild-URL:en). Hälsokontrollen är underkommandot `mock-openai healthcheck` (`FROM scratch`). Mocken är dev-beroende i `docmirror`, så att testerna kan köra den in-process.

## Motivering

En mock behöver inte hyper/axum.

## Konsekvenser

Se [crates/mock-openai/AGENTS.md](../../crates/mock-openai/AGENTS.md).
