# 0120 Modellgrind med vLLM:s sömnläge

- **Datum:** 2026-12-12
- **Status:** Gällande
- **Källa:** WP11 steg 11.2 (#12); underlag `docs/utredning-bevakning.md` avsnitt 4.1 och 5. Användaren godtog `VLLM_SERVER_DEV_MODE=1` på det interna nätet 2026-12-12.

## Beslut

- **`clients::gate::ModelGate`** per tjänst (`granite-vlm`, `svg-worker`) med backend `none` (standard) eller `vllm-sleep` (`[vlm.gate]`, `[svg.gate]`, `--model-gate`, `DOCMIRROR_MODEL_GATE`). Det finns ingen backend `svcctl` ([0119](0119-ingen-svcctl.md)).
- **Väckning före arbete:** VLM-konverteraren väcker `granite-vlm` innan Docling får ett VLM-anrop och håller den vaken under hela anropet, eftersom Docling anropar `granite-vlm` direkt. `SvgProcessor` väcker `svg-worker` före varje vektorisering. Väckningen är `GET /is_sleeping`, och om tjänsten sover `POST /wake_up`, varefter `/is_sleeping` frågas tills den är vaken, högst `wake_timeout_secs` (120).
- **Sömn:** efter `idle_secs` (600) utan pågående anrop `POST /sleep?level=1&mode=wait`. Nivå 1 behåller vikterna i CPU-RAM, och `wait` låter pågående anrop bli klara. Tjänsten söves aldrig medan en guard lever. `convert --sleep-after` söver direkt efter körningen.
- **Väcks tjänsten inte** blir dokumentet `needs_retry` (VLM: native-resultatet behålls som `partial`; SVG: originalrastret, inga `svg_params`) och konverteras om nästa körning.
- **Tillståndet cachas inte.** Varje väckning frågar tjänsten, så att `watch` och en `convert` för hand mot samma tjänst inte litar på ett inaktuellt tillstånd.
- **Modellkontrollen före körningen (`preflight`) är kvar.** Utredningen ville göra den lat, men det behövdes bara för `svcctl`, där containern är stoppad. Med vLLM-sömn lever API-servern, och `GET /v1/models` antas svara under sömn. `gpu_live_sleep` kontrollerar det.
- **Compose:** en switch, `MODEL_GATE` (`none`|`vllm-sleep`, standard `none`), i profilerna `gpu` och `mock`. Med `vllm-sleep` startar `granite-vlm` (startskriptet i `compose.yaml`) och `svg-worker` (`docker/svg-worker/serve.sh`) med `--enable-sleep-mode` och `VLLM_SERVER_DEV_MODE=1`, och `docmirror` får `DOCMIRROR_MODEL_GATE`. `mock-openai` har alltid `/sleep`, `/wake_up` och `/is_sleeping`.

## Motivering

Sömnen frigör GPU-minnet för vikter och KV-cache när inget skannat dokument eller diagram har kommit på länge, utan kallstart (0,1–0,8 s väckning enligt vLLM mot minuter). `docmirror` är den enda klienten och den enda som vet om kön innehåller VLM- eller SVG-arbete, så den äger logiken. Standard `none` gör att inget ändras förrän sömnläget har verifierats på GPU.

`VLLM_SERVER_DEV_MODE=1` exponerar också utvecklar- och RL-endpoints (`/collective_rpc`, viktuppdateringar). Det godtas, eftersom bara `docling` och `docmirror` når nätverket `backend` (`internal: true`), och bara när `MODEL_GATE=vllm-sleep`.

## Konsekvenser

- Overifierat på GPU: att `granite-vlm` (vLLM 0.35.0 med `--speculative-config` MTP och `--api-server-count 2`) och `svg-worker` (vLLM 0.33.0, patchad) startar och sover med `--enable-sleep-mode`, väckningstiden, och att `/v1/models` svarar under sömn. `scripts/release-check.sh --gpu` startar tjänsterna med `MODEL_GATE=vllm-sleep` och kör `gpu_live_sleep`. Fel rapporteras som buggar.
- vLLM:s sömnläge finns inte på CPU. Där gäller `MODEL_IDLE_UNLOAD_SECS` i `granite-cpu` och `svg-cpu`.
