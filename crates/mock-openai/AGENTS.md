# AGENTS.md – crates/mock-openai

Syfte: OpenAI-kompatibel mock av `granite-vlm` och `svg-worker`, så att VLM- och SVG-vägen kan testas utan GPU (profilen `mock` och testerna i `crates/docmirror`). Reglerna i [rotens AGENTS.md](../../AGENTS.md) gäller också.

## Regler

- **Inga nya externa crates.** Handskriven HTTP/1.1 på `tokio` (`net`, `io-util`) och `serde_json`; ingen hyper/axum ([0060](../../docs/beslut/0060-mock-openai.md)).
- Svaren ska efterlikna vLLM: `GET /v1/models`, `POST /v1/chat/completions` (404 vid fel `model`, SSE för `stream: true`), `/health`, `/healthz`. Sömn-API:t som vLLM med `VLLM_SERVER_DEV_MODE=1`: `POST /sleep`, `POST /wake_up`, `GET /is_sleeping` ([0120](../../docs/beslut/0120-modellgrind-vllm-somn.md)).
- Avbilden är `FROM scratch` (steget `mock-openai` i `docker/docmirror.Dockerfile`), därför är hälsokontrollen underkommandot `mock-openai healthcheck`.
- Craten är dev-beroende i `docmirror`, så att testerna kan köra mocken in-process (`serve_recorded` samlar anropen).
- Ändras DocLang-svaret eller loggraden: kontrollera `vlm_mock_live`, `svg_mock_live` och `wp10_vlm_page_markers`.

## Beteende

- Granite-läget ger DocLang med `VLM-MOCK`, svensk text och `<location value="N"/>` ([0110](../../docs/beslut/0110-vlm-sidmarkorer.md)).
- SVG-läget: `ok`, `broken`, `huge`, `first-broken-then-ok` (trasig första gången per hash av bild-URL:en).
- En JSON-loggrad per anrop (`"event":"chat"`, `model`, `prompt`, `temperature`, `max_tokens`, `top_p`, `top_k`, `repetition_penalty`, bild-URL:ens prefix) ([0073](../../docs/beslut/0073-mock-openai-wp7.md)).
- Under sömn svarar `/v1/chat/completions` 503 (riktig vLLM köar anropet), så att ett anrop utan väckning syns i testerna. `serve_with_events` samlar `sleep …`, `wake_up`, `chat` och `chat_while_asleep`.

## Miljö

`mock-openai` styrs med `MOCK_MODE=granite|svg`, `MOCK_SERVED_MODEL`, `MOCK_SVG=ok|broken|huge|first-broken-then-ok` (i compose `MOCK_SVG` från `.env`), `MOCK_HUGE_BYTES`, `MOCK_DOCLANG_FILE` (eget DocLang-svar), `MOCK_WAKE_DELAY_MS` (väckningstid) och `MOCK_START_ASLEEP=true` (sover från start). Kombinera inte `mock` med `gpu`.

`MOCK_PORT` (standard 8000).

## Uppgift → läs detta

| Uppgift | Läs |
|---|---|
| Köra profilen `mock`, räkna SVG-anrop | [docs/utveckling/integrationstester.md](../../docs/utveckling/integrationstester.md) |
| Varför profilen finns | [0061](../../docs/beslut/0061-profilen-mock.md) |
| Testa craten | `docker compose --profile dev run --rm test cargo test --locked -p mock-openai` |
