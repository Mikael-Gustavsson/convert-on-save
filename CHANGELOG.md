# Ändringslogg

Alla märkbara ändringar i `docmirror` dokumenteras här. Formatet följer
[Keep a Changelog](https://keepachangelog.com/sv/1.1.0/) och projektet använder
[semantisk versionshantering](https://semver.org/lang/sv/). Formatet för källrad,
lägesmarkörer, bildtextblock och `_index.jsonl` är ett publikt gränssnitt och versioneras
separat med `schema` i `_meta`-posten.

## [Ej släppt]

## [0.1.1] - 2026-12-12

Leveransversion: `docmirror` går att köra utan att klona repot. Programmet är oförändrat
sedan 0.1.0; det nya är avbilderna på ghcr.io, en fristående compose-fil och
användardokumentationen (beslut 0121).

### Tillagt

- **Avbilder på ghcr.io** (`linux/amd64`): `ghcr.io/mikael-gustavsson/docmirror`,
  `docmirror-granite-cpu` och `docmirror-svg-cpu`, med taggarna `<version>`,
  `<major>.<minor>` och `latest`. De publiceras av det nya arbetsflödet
  `.github/workflows/release.yml` när en release publiceras.
- **`deploy/compose.yaml`**: fristående stack för användare, utan `build:` och
  utvecklingstjänster. `docmirror watch` och `docling` startar med `docker compose up -d`.
  Granite Docling V2 och Unlimited-SVG på CPU är tilläggsprofilerna `vlm` och `svg`, och
  `fetch-models` hämtar bara de modeller som behövs (`FETCH_MODELS`). `/state` är en
  katalog (`STATE_PATH`), och användaren sätts med `DOCMIRROR_UID`/`DOCMIRROR_GID`.
- **`deploy/env.example`** med färdiga lägen och **`deploy/README.md`**, en snabbstart för
  Linux, macOS och Windows.
- **Releasens filer:** `compose.yaml` (egna avbilder låsta med digest), `env.example`,
  `QUICKSTART.md` och `docmirror-demo.tar.gz` (testkorpusen). Arbetsflödet röktestar
  stacken med de publicerade avbilderna innan filerna laddas upp.
- **`scripts/release-check.sh` steg k (`deploy`)**: den fristående stacken i en tom
  katalog med den lokalt byggda avbilden. Kontrollerar versionstaggarna, `config` för
  alla lägen, att bevakningen blir frisk, invarianterna, en sökning och att en andra
  körning konverterar 0 filer.
- `docs/drift/bevakning.md` (drift med `watch` och `convert`, tidigare i README).

### Ändrat

- **README** är nu en landningssida för användare: kom igång från releasen, hur det
  fungerar, utdata, kända begränsningar och en dokumentationskarta. Profiler, uppmätta
  CPU-tider, fjärrmotorer, konfiguration, körning från källkod och utvärdering är
  flyttade till `docs/drift/` och `docs/utveckling/`.
- Release-agenten skriver anteckningarna för användare ("Kör den här versionen" först),
  väntar på arbetsflödet och kontrollerar att avbilderna går att hämta anonymt.
- Repot är publikt.

### Rättat

- README påstod under Kända begränsningar att det inte fanns någon realtidsuppdatering
  (inotify), och punkten "Fel." i bevakningsavsnittet var avklippt.

### Kända begränsningar

- `convert` och `watch` mot samma `DST` får inte köras samtidigt (inget lås ännu).
  Snabbstarten säger att bevakningen ska stoppas först.
- Avbilderna finns bara för `linux/amd64`; `docling-rs-serve` saknar arm64.
- GPU-stacken publiceras inte och kräver en klon. Den är fortfarande inte körd på GPU.

## [0.1.0] - 2026-12-12

Första versionen (PoC): ett skrivskyddat källträd speglas till Markdown med SVG-bilder och
ett metadataindex, sökbart med `rg` utan vektordatabas. Speglingen körs som en långlivad
bevakning (`docmirror watch`) eller som engångskörning (`convert`). Modellerna kan köras på
GPU, på CPU eller på en fjärrmaskin. Verifierad på CPU och mot mockar; GPU-delarna
(Granite Docling V2, Unlimited-SVG, vLLM:s sömnläge) är definierade men inte körda på GPU
(se Kända begränsningar).

### Tillagt

- **Steg 0 (#1):** kartläggning av docling-rs-serve 2.100.1 (API, bilder, proveniens, OCR
  på svenska) och modellservrarna; versionslåsning av vLLM, Granite Docling V2,
  Unlimited-SVG, docling-serve och Rust-avbilden (`docs/steg0-*.md`); verkliga
  Docling-svar som mockdata.
- **WP1 (#2):** Cargo-workspace och CLI (`convert`, `healthcheck`), typad konfiguration
  (`config.toml` = standardvärden), flerstegsbygge (`lint`, `test`, `runtime` som
  `FROM scratch` med statisk musl-binär och användare 65532), `compose.yaml` med
  profilerna `gpu`, `cpu`, `docling-py`, `fetch-models` och `dev`, pre-commit-hook och CI.
- **WP2 (#3):** deterministisk syntetisk testkorpus (18 filer: PDF med textlager,
  skannad PDF, DOCX, PPTX, XLSX, HTML, flersidig TIFF, foto, diagram, undantag, format
  som inte stöds) och 25 sökfrågor med förväntad källa och läge.
- **WP3 (#4):** sökvägar (NFC, kollisioner med `~<id>`-suffix, reserverade namn,
  `source_url`), atomisk skrivning, slumpade 128-bitars id:n, `_index.jsonl`, journal
  i `/state` och avstämning.
- **WP4 (#5):** crawler (`exclude`, `.docmirror-ignore`, dolda filer och temporärfiler),
  router, writer (frontmatter, källrad, `docmirror:loc`-markörer, bildtextblock),
  inkrementell pipeline med `--force`, `--force-svg`, `--prune`, `--dry-run`, och
  `invariants::check`.
- **WP5 (#6):** Docling-klient för `rs` och `py` med omförsök, tidsgränser och
  samtidighetsgräns; mappning av DoclingDocument med sid-, bild- och bladmarkörer;
  flersidig TIFF delas per sida; textnormalisering (NFC, ligaturer, avstavning).
- **WP6 (#7):** VLM-vägen med Granite Docling V2 (`--model 500m|2b`, modellkontroll mot
  `/v1/models` före första skrivningen), omroutning av skannade PDF:er, `mock-openai`
  och profilen `mock` för VLM- och SVG-vägen utan GPU.
- **WP7 (#8):** bildklassificering (diagram/foto), förbehandling som Unlimited-SVG:s
  referensklient, SVG-generering med validering, ett omförsök och reserv till
  originalraster (`vector_failed`), deduplicering på `svg_params`, `<metadata>` med
  asset-id, och `docker/svg-worker.Dockerfile` med processor-patchen verifierad vid build.
- **WP8 (#9):** `docmirror evaluate` med rapport (genomströmning, statusfördelning,
  SVG-statistik, bildtext som `<text>`, original bredvid renderad SVG), sök- och
  spårbarhetstestet och `--fail-under`.
- **WP9 (#10):**
  - `scripts/release-check.sh`: git-kontroll, `compose config` för alla profiler,
    `lint`/`test`/`runtime`/`mock-openai`-bygge med kontroll att runtime-avbilden saknar
    skal, integrationstester, end-to-end i profilerna `cpu` och `mock` (`MOCK_SVG=ok` och
    `broken`), valfritt `--with-svg-worker` och `--gpu`; sammanfattning i
    `release-check-summary.md`.
  - Release-agent `.claude/agents/release.md` (tagg och GitHub-release bara när allt är
    grönt).
  - `docmirror check DST`: kontrollerar `DST`-invarianterna (slutkod 1 vid brott), för
    drift och release-kontrollen.
  - `docmirror evaluate --report-label LABEL`: rapporten heter
    `eval-<datum>-<etikett>.md`, så att rapporterna i `reports/` är oredigerad utdata.
  - Fullständiga licenstexter för tredjepartscrates i runtime-avbilden
    (`/licenses/THIRD-PARTY-LICENSES.txt`, cargo-about 0.9.3 med `about.toml`).
  - Ignorerat GPU-test `gpu_live_svg` (riktig `svg-worker`).
  - `README.md` och den här ändringsloggen.

- **WP11 steg 11.2 (#12):** modellgrind (`clients::gate`) som väcker `granite-vlm` och
  `svg-worker` med vLLM:s sömnläge innan VLM- eller SVG-arbete skickas och söver dem
  (`POST /sleep?level=1&mode=wait`) efter `idle_secs` utan anrop. Nya avsnitt
  `[vlm.gate]` och `[svg.gate]` (`backend = "none"|"vllm-sleep"`, `idle_secs`,
  `wake_timeout_secs`), flaggan `--model-gate` (`DOCMIRROR_MODEL_GATE`) och
  `convert --sleep-after`. En tjänst som inte vaknar ger `needs_retry`. Compose:
  `MODEL_GATE=vllm-sleep` startar `granite-vlm` och `svg-worker` med
  `--enable-sleep-mode` och `VLLM_SERVER_DEV_MODE=1` (standard `none`). `mock-openai`
  har `/sleep`, `/wake_up` och `/is_sleeping` (`MOCK_WAKE_DELAY_MS`,
  `MOCK_START_ASLEEP`). Inte verifierat på GPU (`gpu_live_sleep`). Steg 11.4
  (`svcctl`) är struket (beslut 0119), och nattlig körning med timer stöds inte längre
  (beslut 0118).
- **WP11 (#12, steg 11.1 och 11.3):** `docmirror watch SRC DST`, långlivad bevakning som
  ersätter den nattliga timern: pass vid start, vid filhändelser (inotify, bara på lokala
  Linux-filsystem enligt `/proc/self/mountinfo`; craten `inotify`, ISC) och med polltidur
  (`watch.poll_interval_secs`, 60 s), settle-tid (`watch.settle_secs`, 10 s: unga filer
  skjuts upp och behåller sin utdata), högst ett väntande pass, daglig full avstämning med
  SHA-256 (`watch.full_reconcile_at`, 03:00 lokal tid enligt POSIX-`TZ`, eller
  `full_reconcile_interval_secs`), spärr mot massborttagning (`max_delete_ratio` 0,2,
  `max_delete_floor` 10, tomt `SRC`), statusfil `/state/watch-status.json`, en körlogg
  per dygn och SIGTERM med kontrollpunkt. Nytt avsnitt `[watch]` i `config.toml`.
- `docmirror healthcheck --watch`: kod 1 om statusfilen saknas eller är inaktuell.
- Compose: `docmirror-watch`, `docmirror-watch-cpu`, `docmirror-watch-cpu-vlm`,
  `docmirror-watch-mock` (`restart: unless-stopped`), samt `docmirror-watch-live` och
  `itest-watch` (levande test i profilen `mock`). README: drift med `watch`; nattlig timer
  (systemd, Schemaläggaren) stöds inte längre (beslut 0118).
- `scripts/release-check.sh --watch` (steg j): levande test med inotify och med polling,
  och slutkod 0 efter SIGTERM.
- **WP10 (#11):** Granite Docling V2 och Unlimited-SVG på CPU, i egna avbilder
  `granite-cpu` och `svg-cpu` (python-slim, låsta CPU-hjul, användare 65532,
  skrivskyddade, pytest i byggsteget `test`). Nya profiler: `cpu-vlm`, `cpu-svg`,
  `cpu-vlm-vllm` (Granite i `vllm/vllm-openai-cpu`) och `remote` (fjärrmotorer över
  nätverket `remote`). `mem_limit` per modelltjänst.
- Fjärrmotorer: `vlm.api_key`/`svg.api_key` ur `DOCMIRROR_VLM_API_KEY`/`DOCMIRROR_SVG_API_KEY`
  (Bearer, loggas aldrig), `--vlm-url`, `--svg-url`, `--svg-timeout-secs`. https med
  Mozillas rötter inbyggda (`webpki-roots`), `SSL_CERT_FILE` och `http.extra_ca_file`.
- `scripts/release-check.sh --cpu-models`: profilen `cpu-vlm` med riktig Granite 500M på
  CPU (frågor, VLM-väg med `page=1`/`page=2`, invarianter). Steg b validerar alla tio
  profiler och två kombinationer.
- Rapporten `reports/eval-2026-12-11-cpu-vlm.md`.

### Rättat

- En flersidig PDF på VLM-vägen fick bara en sidmarkör, eftersom docling-rs VLM-väg ger tom
  proveniens. Nu konverteras den sida för sida (`pages=N-N`) och varje sida får
  `page=N`. Misslyckas en sida blir dokumentet `partial`. `mock-openai` svarar med
  `<location>`-markörer.

### Kända begränsningar

- Ingen körning på NVIDIA-GPU ännu: `granite-vlm` (vLLM v0.35.0) och `svg-worker`
  (vLLM v0.33.0 + patch) är definierade och byggda men bara verifierade mot mockar.
  `gpu_live_granite`, `gpu_live_svg`, GPU-minnesfördelningen och utvärderingen med
  riktiga modeller (500M mot 2B, SVG-kvalitet) är öppna.
- Svensk kvalitet i Granite Docling V2 är okänd (svenska saknas i modellkortet).
  Fristående bilder går därför alltid native med Tesseract `swe`.
- `py`-backenden är testad mot mock, inte mot en körande `docling-serve`.
- Klassificeringens tröskelvärden är kalibrerade på syntetiska bilder.
- vLLM:s sömnläge (`MODEL_GATE=vllm-sleep`, WP11.2) är bara verifierat mot mockar;
  `gpu_live_sleep` är öppet. Standard är `MODEL_GATE=none`.

[Ej släppt]: https://github.com/Mikael-Gustavsson/convert-on-save/compare/v0.1.1...HEAD
[0.1.1]: https://github.com/Mikael-Gustavsson/convert-on-save/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/Mikael-Gustavsson/convert-on-save/releases/tag/v0.1.0
