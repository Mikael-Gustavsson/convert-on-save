# Konfiguration

Syfte: var konfigurationen kommer ifrån, vilka miljövariabler som gäller och vad hälsokontrollen kontrollerar. Varje nyckel med standardvärde står i `config.toml` i roten.

`config.toml` i projektroten är en dokumenterad exempelfil som exakt motsvarar standardvärdena (kontrolleras av ett enhetstest). Den monteras på `/config/config.toml`. Prioritet: standardvärden < fil < miljövariabler (`DOCMIRROR_CONFIG`, `DOCMIRROR_SOURCE_URL_BASE`, `DOCMIRROR_NO_SVG`, `DOCMIRROR_NO_VLM`, `DOCMIRROR_VLM_MODEL` (`--model`), `DOCMIRROR_VLM_URL`, `DOCMIRROR_SVG_URL`, `DOCMIRROR_SVG_TIMEOUT_SECS`, `DOCMIRROR_DOCLING_BACKEND`, `DOCMIRROR_LOG_FORMAT`, `DOCMIRROR_LOG_LEVEL`, `DOCMIRROR_WATCH_EVENTS` (`watch --events`), `DOCMIRROR_MODEL_GATE` (`--model-gate`, sätter `vlm.gate.backend` och `svg.gate.backend`), `TZ` (tidszon för `watch.full_reconcile_at`, POSIX-sträng); API-nycklar bara ur miljön: `DOCMIRROR_VLM_API_KEY`, `DOCMIRROR_SVG_API_KEY`) och CLI-flaggor.

`docmirror healthcheck` läser konfigurationen (uttrycklig `--config` måste finnas; annars `/config/config.toml` om den finns, annars standardvärden), validerar den, skriver `ok` och avslutar med kod 0. Vid fel loggas orsaken och koden blir 1.

`docmirror healthcheck --watch` kontrollerar dessutom statusfilen från `watch` (`watch.status_file`, standard `<state_dir>/watch-status.json`): kod 1 om den saknas, om `watch` har stoppat eller om hjärtslaget är äldre än `stale_after_secs` (3 × pollintervallet, minst 300 s).

Avsnittet `[watch]` i `config.toml`: `poll_interval_secs` (60), `settle_secs` (10), `events` (`auto`|`on`|`off`), `event_debounce_ms` (2000), `full_reconcile_at` (`"03:00"` eller `"off"`), `full_reconcile_interval_secs` (0 = klockslaget gäller), `prune` (true), `max_delete_ratio` (0,2), `max_delete_floor` (10), `status_file` (`"watch-status.json"`, relativ till `state_dir`; tom = av).

Avsnitten `[vlm.gate]` och `[svg.gate]` (WP11.2): `backend` (`none`|`vllm-sleep`), `idle_secs` (600; 0 = söv aldrig under körningen), `wake_timeout_secs` (120). I compose styrs allt med `MODEL_GATE` i `.env` ([crates/docmirror/docs/modellgrind.md](../../crates/docmirror/docs/modellgrind.md), [0120](../beslut/0120-modellgrind-vllm-somn.md)).

## Nycklar som beslut har lagt till

- Storleksgränser: `max_file_size` (512 MiB), `docling.max_response_bytes` (256 MiB) och `svg.max_svg_bytes` ([0105](../beslut/0105-review-14-storleksgranser.md)).
- `shutdown_grace_secs` (60) vid SIGTERM/SIGINT ([0100](../beslut/0100-review-09-sigterm.md)); `exclude_case_insensitive` ([0098](../beslut/0098-review-07-exclude-nfc.md)).
- `vlm.min_chars_per_page` (50) ([0057](../beslut/0057-routing-textlager.md)), `vlm.model` ([0054](../beslut/0054-modellval-granite-model.md)), `vlm.fine_route` ([0008](../beslut/0008-fine-route-for-alla-sidor.md)).
- `docling.skip_page_furniture` ([0048](../beslut/0048-mappning-doclingdocument.md)), `ocr_engine`/`ocr_lang` ([0010](../beslut/0010-ocr-tesseract-swe.md)).
- `images`: klassificeringen ([0064](../beslut/0064-bildklassificering.md)); `svg.model_repo`, `svg.retry_temperature` och `svg_params` ([0069](../beslut/0069-svg-params.md), [0017](../beslut/0017-svg-retry-temperature.md)).
- `http.max_retries`, `backoff_initial_ms`, `backoff_max_ms` ([0043](../beslut/0043-omforsok.md)), `http.extra_ca_file` och API-nycklar ([0109](../beslut/0109-fjarrmotorer-och-tls.md)).
- Rekommenderade tidsgränser på CPU: `docling.vlm_timeout` (`DOCLING_VLM_TIMEOUT`) 600 s för 500M och 1200 s för 2B, `svg.timeout_secs` 7200 (`CPU_SVG_TIMEOUT_SECS`).
- `[watch]`: [crates/docmirror/docs/watch.md](../../crates/docmirror/docs/watch.md).

## Källadress, undantag och storleksgräns

**`SOURCE_URL_BASE`** är originalets adress *så som användaren når den*, inte containerns `/src`. Den blir bas för `source_url` i varje `.md`, t.ex. `file://filserver.example/projekt/`, `\\filserver\projekt\` eller en `https://`-adress. Saknas den används den relativa `source_path` och en varning loggas.

Undantag: `exclude = ["känsligt/**"]` i `config.toml`, eller en fil `.docmirror-ignore` i en katalog (hela katalogen hoppas över). Undantagna filer får ingen `.md`, och tidigare utdata för dem tas bort. Mönster och sökvägar jämförs i Unicode NFC och (standard, `exclude_case_insensitive = true`) skiftlägesokänsligt. Ett reserverat namn i källroten (`_assets`, `_index.jsonl`) som är undantaget stoppar inte körningen.

**Storleksgräns:** källfiler större än `max_file_size` (standard 512 MiB) konverteras inte. De får en `.md` med status `unsupported` och orsaken "filen är större än max_file_size". Svar från Docling begränsas av `docling.max_response_bytes` (256 MiB).

## Var inställningarna sätts

| Var | Vad |
|---|---|
| `.env` | Repots `compose.yaml`: från `.env.example` (`SRC_PATH`, `DST_PATH`, `SOURCE_URL_BASE`, `GRANITE_MODEL`, GPU-minnesandelar, `MODEL_GATE`, CPU- och fjärrmotorer). Den fristående stacken: från [`deploy/env.example`](../../deploy/env.example) (dessutom `STATE_PATH`, `DOCMIRROR_UID`/`GID`, `COMPOSE_PROFILES`, `DOCMIRROR_NO_VLM`/`NO_SVG`, `FETCH_MODELS`). Checkas aldrig in |
| [`config.toml`](../../config.toml) | Alla inställningar med kommentarer; filen är exakt standardvärdena och finns inbakad i avbilden på `/config/config.toml`. En egen fil monteras ovanpå |
| Miljö (`DOCMIRROR_*`) och flaggor | Överstyr filen, se listan ovan |
