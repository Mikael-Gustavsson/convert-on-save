# docmirror

`docmirror` speglar ett skrivskyddat källträd (en projektkatalog på en filserver) till ett
målträd med **en Markdown-fil per källfil**, så att en LLM, eller en människa, kan hitta
och citera allt ett projekt har producerat med vanliga verktyg som `rg`, `grep`, `find` och
`cat`. Det behövs **ingen vektordatabas och ingen RAG-plattform**: text i PDF, Office-filer,
skannade sidor, bilder, tabeller och diagram blir vanlig sökbar text, och varje träff kan
härledas till originalfilen och oftast till sida, bild eller blad.

Bakgrund och val av lösning: [omvärldsanalysen](omvarldsanalys-ai-first-dokumentlager.md).
Uppdraget: [specifikation.md](specifikation.md). Krav och arbetspaket: [docs/PRD.md](docs/PRD.md).
Instruktioner för utvecklare och agenter: [AGENTS.md](AGENTS.md).

> **Status:** PoC, version 0.1.0. Verifierad på CPU och mot mockar. Delarna som kräver
> NVIDIA-GPU (Granite Docling V2 och Unlimited-SVG) är definierade men inte körda på GPU.
> Båda modellerna är däremot körda på CPU (profilerna `cpu-vlm` och `cpu-svg`);
> se [Kända begränsningar](#kända-begränsningar).

## Arkitektur

![Systemöversikt: docmirror, docling, granite-vlm, svg-worker, nätverk och volymer](docs/diagrams/oversikt.svg)

All körning sker i containrar via [`compose.yaml`](compose.yaml). `docmirror` är en
statiskt länkad Rust-binär i en tom avbild (`FROM scratch`, cirka 16 MB, användare
65532) som bara pratar HTTP; all ML körs i egna containrar. `docling` konverterar
dokumenten (native, eller via Granite Docling V2 i `granite-vlm` för skannade sidor),
och `svg-worker` (Unlimited-SVG) ritar om diagram som SVG. Foton och diagram som inte
blir giltig SVG sparas som originalraster. Nätverket `backend` är internt; bara
`fetch-models` når internet, för att hämta modellvikterna.

En bild per delsystem (docmirror, docling, granite-vlm, svg-worker, utdata, bygge och
profiler) med gränssnitt, modeller och versioner: [docs/arkitektur.md](docs/arkitektur.md).

Körningen är inkrementell: oförändrade filer (storlek, mtime, SHA-256) konverteras inte
igen, borttagna eller undantagna källor städas, och samma bild i flera dokument lagras
och vektoriseras en gång.

## Snabbstart (profilen `cpu`)

Profilen `cpu` kräver ingen GPU: native-konvertering och OCR i `docling`, ingen VLM och
ingen SVG (bilder sparas som originalraster med sin OCR-text). Det enda som behövs på
värden är Docker med compose v2 (eller Podman).

### Linux

```sh
git clone https://github.com/Mikael-Gustavsson/convert-on-save.git
cd convert-on-save
cp .env.example .env
# Redigera .env: SRC_PATH=/srv/projekt, DST_PATH=/srv/projekt-md,
# SOURCE_URL_BASE=file://filserver.example/projekt/
mkdir -p /srv/projekt-md
sudo chown 65532:65532 /srv/projekt-md          # containern kör som 65532
docker compose --profile cpu build docmirror-cpu
docker compose --profile cpu run --rm docmirror-cpu convert /src /dst
docker compose --profile cpu down               # stoppar docling
```

### Windows (PowerShell, Docker Desktop)

```powershell
git clone https://github.com/Mikael-Gustavsson/convert-on-save.git
cd convert-on-save
Copy-Item .env.example .env
# Redigera .env, t.ex.:
#   SRC_PATH=D:/projekt
#   DST_PATH=D:/projekt-md
#   SOURCE_URL_BASE=file://filserver.example/projekt/
New-Item -ItemType Directory -Force D:\projekt-md
docker compose --profile cpu build docmirror-cpu
docker compose --profile cpu run --rm docmirror-cpu convert /src /dst
docker compose --profile cpu down
```

Använd snedstreck (`D:/projekt`) i `.env`. Kör du kommandona i Git Bash i stället för
PowerShell: sätt `MSYS_NO_PATHCONV=1`, annars skrivs `/src` och `/dst` om till
Windows-sökvägar.

Första körningen hämtar `docling-rs-serve` (cirka 3 GB) och väntar på att den är frisk.
Andra körningen konverterar bara det som ändrats. Flaggor: `--force` (skriv om alla `.md`),
`--prune` (ta bort utdata för källor som försvunnit), `--dry-run`, `--workers N`.
Slutkod 0 = allt gick, 2 = någon fil fick `failed` (försöks igen nästa körning),
1 = körningen avbröts.

Kontrollera resultatet:

```sh
docker compose --profile cpu run --rm --no-deps docmirror-cpu check /dst   # invarianterna
```

## Konfiguration

| Var | Vad |
|---|---|
| `.env` (från `.env.example`, checkas aldrig in) | `SRC_PATH`, `DST_PATH`, `SOURCE_URL_BASE`, `GRANITE_MODEL=500m\|2b`, GPU-minnesandelar, `MOCK_SVG` |
| [`config.toml`](config.toml) | Alla inställningar med kommentarer; filen är exakt standardvärdena. Monteras på `/config/config.toml` |
| Miljö (`DOCMIRROR_*`) och flaggor | Överstyr filen: `DOCMIRROR_SOURCE_URL_BASE`, `DOCMIRROR_NO_VLM`, `DOCMIRROR_NO_SVG`, `DOCMIRROR_VLM_MODEL`, `DOCMIRROR_VLM_URL`, `DOCMIRROR_SVG_URL`, `DOCMIRROR_SVG_TIMEOUT_SECS`, `DOCMIRROR_DOCLING_BACKEND`, `DOCMIRROR_LOG_FORMAT`, `DOCMIRROR_LOG_LEVEL`; nycklar bara ur miljön: `DOCMIRROR_VLM_API_KEY`, `DOCMIRROR_SVG_API_KEY` |

**`SOURCE_URL_BASE`** är originalets adress *så som användaren når den*, inte containerns
`/src`. Den blir bas för `source_url` i varje `.md`, t.ex. `file://filserver.example/projekt/`,
`\\filserver\projekt\` eller en `https://`-adress. Saknas den används den relativa
`source_path` och en varning loggas.

Undantag: `exclude = ["känsligt/**"]` i `config.toml`, eller en fil `.docmirror-ignore` i en
katalog (hela katalogen hoppas över). Undantagna filer får ingen `.md`, och tidigare utdata
för dem tas bort.

Mönster och sökvägar jämförs i Unicode NFC och (standard, `exclude_case_insensitive = true`)
skiftlägesokänsligt. Ett reserverat namn i källroten (`_assets`, `_index.jsonl`) som är
undantaget stoppar inte körningen.

**Storleksgräns:** källfiler större än `max_file_size` (standard 512 MiB) konverteras inte.
De får en `.md` med status `unsupported` och orsaken "filen är större än max_file_size".
Svar från Docling begränsas av `docling.max_response_bytes` (256 MiB).

## Profiler

| Profil | Kommando | Innehåll |
|---|---|---|
| `gpu` | `docker compose --profile gpu run --rm docmirror convert /src /dst [--model 500m\|2b]` | `docling` + `granite-vlm` + `svg-worker`: full körning med VLM för skannat och SVG för diagram |
| `cpu` | `docker compose --profile cpu run --rm docmirror-cpu convert /src /dst` | Bara `docling` på CPU; `--no-vlm` och `--no-svg` är implicita |
| `mock` | `docker compose --profile mock run --rm docmirror-mock convert /src /dst` | VLM- och SVG-vägen mot mockar, utan GPU (för test, inte för produktion) |
| `docling-py` | `docker compose --profile docling-py run --rm docmirror-py convert /src /dst` | Python-`docling-serve` i stället för Rust-porten (CPU) |
| `cpu-vlm` | `docker compose --profile cpu-vlm run --rm docmirror-cpu-vlm convert /src /dst` | `docling` + `granite-cpu`: riktig Granite Docling V2 på CPU för skannade sidor, ingen SVG |
| `cpu-svg` | `docker compose --profile cpu-svg run --rm docmirror-cpu-svg convert /src /dst` | `docling` + `svg-cpu`: Unlimited-SVG på CPU för diagram, ingen VLM (långsamt, se nedan) |
| `cpu-vlm-vllm` | `docker compose --profile cpu-vlm-vllm run --rm docmirror-cpu-vlm convert /src /dst` | Som `cpu-vlm` men Granite i vLLM:s CPU-avbild (7–8 GiB RAM) |
| `remote` | `docker compose --profile remote run --rm docmirror-remote convert /src /dst` | Granite och Unlimited-SVG på en annan maskin (`REMOTE_VLM_URL`, `REMOTE_SVG_URL`, nycklar i `.env`) |
| `fetch-models` | `docker compose --profile fetch-models run --rm fetch-models` | Laddar ner modellvikterna (en gång, kräver internet) |
| `dev` | `docker compose --profile dev run --rm test` | Verktygskedjan i container: `fmt`, `lint`, `test`, `itest`, `fixtures` |

Kombinera inte `gpu`/`cpu` med `docling-py`, och inte `gpu` med `mock` (samma
nätverksnamn). `gpu` kräver NVIDIA Container Toolkit och att `fetch-models` har körts.
Profilerna `cpu-vlm`, `cpu-svg` och `cpu-vlm-vllm` kräver också `fetch-models` men ingen
GPU. `cpu-svg` kan kombineras med `cpu-vlm` (VLM och SVG på CPU):
`docker compose --profile cpu-vlm --profile cpu-svg run --rm -e DOCMIRROR_NO_SVG=false docmirror-cpu-vlm convert /src /dst`.
Alla giltiga kombinationer står i huvudet i [`compose.yaml`](compose.yaml).
Vilka tjänster varje profil startar: [docs/diagrams/profiler.svg](docs/diagrams/profiler.svg).

### Utan GPU: modellerna på CPU

Granite Docling V2 och Unlimited-SVG körs på CPU i egna små avbilder (`granite-cpu`,
`svg-cpu`: Python med låsta CPU-hjul, användare 65532, skrivskyddat filsystem, vikter
från volymen `models`). Uppmätt med Docker Desktop (8 vCPU, 15 GiB, ingen GPU):

| Vad | Tid | RAM |
|---|---|---|
| Granite 500M (`granite-cpu`), laddning | 8 s | 0,75 GiB |
| Granite 500M, lätt sida (skannat avtal) | 13–17 s per sida | 0,75 GiB |
| Granite 500M, tät sida | cirka 130 s | 0,75 GiB |
| `skannat-avtal.pdf` (2 sidor), hela vägen genom docling | 33 s | |
| Unlimited-SVG (`svg-cpu`), laddning | 43–46 s | topp cirka 13 GiB, sedan 2,3 GiB |
| Unlimited-SVG, enkelt organisationsschema (640 token) | 100 s (6–7 token/s) | cirka 5 GiB |
| Unlimited-SVG, komplext diagram (5–15k token) | 15–80 min | |

Granite på CPU duger alltså för skannade dokument. SVG på CPU passar för få diagram och en
nattkörning med lång tidsgräns (`CPU_SVG_TIMEOUT_SECS`, standard 7200 s). Rekommenderade
tidsgränser: `DOCLING_VLM_TIMEOUT=600` för 500M och 1200 för 2B (`GRANITE_MODEL=2b`,
`GRANITE_CPU_MEM_LIMIT=8g`). `GRANITE_IDLE_UNLOAD_SECS`/`SVG_IDLE_UNLOAD_SECS` släpper
modellen ur minnet efter tomgång. Utvärdering: [reports/eval-2026-12-11-cpu-vlm.md](reports/eval-2026-12-11-cpu-vlm.md).

### Fjärrmotorer

Profilen `remote` skickar VLM- och SVG-anropen till en annan maskin (t.ex. en GPU-server
med vLLM, eller `granite-cpu`/`svg-cpu` med `API_KEY`) bakom ett OpenAI-kompatibelt API.
Sätt `REMOTE_VLM_URL`, `REMOTE_SVG_URL`, `REMOTE_VLM_API_KEY` och `REMOTE_SVG_API_KEY` i
`.env`. Nycklarna skickas som `Authorization: Bearer`, läses bara ur miljön
(`DOCMIRROR_VLM_API_KEY`/`DOCMIRROR_SVG_API_KEY`) och loggas aldrig. `https://` fungerar
direkt för certifikat från publika CA:er (Mozillas rötter är inbyggda). Har du en egen CA:
montera PEM-filen och sätt `SSL_CERT_FILE` (eller `http.extra_ca_file` i `config.toml`).
Bara `docmirror-remote` och `docling-remote` når nätverket `remote`. `backend` förblir
internt.

## Drift: bevakning (`docmirror watch`)

Standard är en långlivad tjänst som speglar ändringar löpande (WP11). Den kör samma
inkrementella pass som `convert`: ett vid start, sedan efter varje filhändelse eller
polltidur, och en full avstämning (SHA-256 av alla filer) varje natt. Den ersätter den
nattliga timern.

```sh
docker compose --profile cpu up -d docmirror-watch-cpu        # gpu: docmirror-watch,
                                                              # cpu-vlm: docmirror-watch-cpu-vlm,
                                                              # mock: docmirror-watch-mock
docker compose --profile cpu logs -f docmirror-watch-cpu      # en rad "watch pass finished" per pass
docker compose --profile cpu exec docmirror-watch-cpu /docmirror healthcheck --watch
docker compose --profile cpu stop docmirror-watch-cpu         # SIGTERM: kontrollpunkt, kod 0
```

Tjänsterna har `restart: unless-stopped`, `init: true` och `stop_grace_period: 90s`, och
startar alltså om efter en omstart av Docker. Med `docker compose run` går samma sak:
`docker compose --profile cpu run --rm docmirror-cpu watch /src /dst [--poll-interval 60]
[--settle 10] [--events auto|on|off] [--no-prune]`.

- **Hur ändringar märks.** Polling fungerar överallt. Ett pass över 20 000 oförändrade
  filer tar cirka 1 s på en lokal Linux-disk eller en namngiven volym, men cirka 1 minut
  genom en Windows-bind-montering i Docker Desktop. Där bör `watch.poll_interval_secs`
  vara minst 10 gånger passtiden. Filhändelser (inotify) används automatiskt
  (`watch.events = "auto"`) när `SRC` ligger på ett lokalt Linux-filsystem (ext4, xfs,
  btrfs, tmpfs, en namngiven volym). Då startar ett pass cirka 2 s efter ändringen.
  **Windows-sökvägar i Docker Desktop (9p), macOS (virtiofs), SMB/CIFS och NFS ger inga
  tillförlitliga händelser**, så där gäller bara polling (se
  [docs/utredning-bevakning.md](docs/utredning-bevakning.md)).
- **Settle-tid.** En fil som ändrats de senaste `watch.settle_secs` (10 s) konverteras
  inte ännu. Den gamla `.md` ligger kvar, och ett nytt pass körs när filen har legat
  still. Det fångar Office-filer som sparas i flera steg och stora kopior som fortfarande
  växer.
- **Nattlig avstämning.** Varje natt kl. `watch.full_reconcile_at` (03:00) jämförs alla
  källfiler med SHA-256 i stället för storlek och mtime. Tiden är lokal enligt `TZ`.
  Avbilden saknar tidszonsdatabas, så compose sätter en POSIX-sträng
  (`WATCH_TZ`, standard `CET-1CEST,M3.5.0,M10.5.0/3`, svensk tid med sommartid). På en
  Linux-värd kan man i stället montera `/etc/localtime:ro`, eller `/usr/share/zoneinfo:ro`
  och sätta `TZ=Europe/Stockholm`. Med `full_reconcile_interval_secs` blir det ett fast
  intervall i stället.
- **Borttagning och spärr.** Försvunna källor tas bort (`watch.prune = true`). Om ett
  pass skulle ta bort mer än `max_delete_ratio` (20 %) av dokumenten (och fler än
  `max_delete_floor`, 10), eller om `SRC` är tomt medan indexet har dokument (avmonterad
  disk), tas inget bort. Passet loggar ett fel och utdata ligger kvar. Är borttagningen
  avsedd körs `docmirror convert /src /dst --prune` en gång för hand.
- **Status och hälsa.** `/state/watch-status.json` innehåller senaste passet (antal
  filer, konverterade, uppskjutna, borttagna, fel), nästa nattliga avstämning och ett
  hjärtslag var 30:e sekund. `docmirror healthcheck --watch` (compose-hälsokontrollen)
  ger kod 1 om filen saknas eller hjärtslaget är äldre än `stale_after_secs`
  (3 × pollintervallet, minst 300 s). Körloggen är en fil per dygn,
  `/state/logs/watch-<datum>.jsonl`.
- **Fel.** Saknas `SRC` eller svarar inte docling loggas passet som fel och görs om vid
  nästa utlösare. Fel i `DST`, index eller journal avslutar tjänsten (kod 1), och Docker
  startar om den.

### Alternativ: nattlig körning

`docmirror convert` är ett batchjobb. Kör det nattligt om en långlivad tjänst inte
passar; varje körning tar bara det som ändrats.

**Linux (systemd):** `/etc/systemd/system/docmirror.service`

```ini
[Unit]
Description=docmirror: spegla projektkatalogen till Markdown
Requires=docker.service
After=docker.service network-online.target

[Service]
Type=oneshot
WorkingDirectory=/opt/convert-on-save
ExecStart=/usr/bin/docker compose --profile cpu run --rm docmirror-cpu convert /src /dst --prune
ExecStartPost=/usr/bin/docker compose --profile cpu down
# Slutkod 2 = enstaka filer misslyckades; de försöks igen nästa natt.
# 130 = avbruten av SIGTERM/SIGINT efter kontrollpunkt; resten tas nästa körning.
SuccessExitStatus=2 130
```

`/etc/systemd/system/docmirror.timer`

```ini
[Unit]
Description=docmirror varje natt

[Timer]
OnCalendar=*-*-* 02:30
Persistent=true
RandomizedDelaySec=10m

[Install]
WantedBy=timers.target
```

```sh
sudo systemctl daemon-reload && sudo systemctl enable --now docmirror.timer
journalctl -u docmirror.service      # sammanfattningen är en JSON-rad {"summary":…}
```

**Windows (Schemaläggaren):**

```powershell
$action = New-ScheduledTaskAction -Execute "docker" `
  -Argument "compose --profile cpu run --rm docmirror-cpu convert /src /dst --prune" `
  -WorkingDirectory "C:\drift\convert-on-save"
$trigger = New-ScheduledTaskTrigger -Daily -At 02:30
Register-ScheduledTask -TaskName "docmirror" -Action $action -Trigger $trigger `
  -Description "Spegla projektkatalogen till Markdown" -RunLevel Limited
```

Docker Desktop måste vara igång för användaren som kör uppgiften. Körloggar
(`run-<tid>.jsonl`) och journal ligger i volymen `state` (`/state`), aldrig i `DST`.

**En state-volym per `DST`.** Journalen i `state` hör till ett bestämt `DST` (`dst_id` i
`_index.jsonl`). Pekar samma volym på ett annat `DST` avbryts körningen med ett fel; använd
en egen volym per `DST`, eller `convert --discard-journal` om den gamla journalen ska kastas.
`state_dir` får inte ligga i `SRC` eller `DST` (kontrolleras på kanoniska sökvägar).

**Signaler.** `docker compose stop` och Ctrl-C skickar SIGTERM/SIGINT (via `init: true`).
docmirror startar då inga nya filer, låter pågående bli klara inom `shutdown_grace_secs`
(60 s; compose väntar `stop_grace_period: 90s`), skriver kontrollpunkt och avslutar med
slutkod 130. Efter SIGKILL eller strömavbrott återställer nästa körning läget från
journalen och avstämningen.

Kataloger och filer i `SRC` som inte kan läsas listas som varning, och deras utdata
behålls även med `--prune`. Kan en `.md` inte skrivas (t.ex. för långt namn) listas filen
som misslyckad (slutkod 2) och försöks igen nästa körning.

## Utdata

![Utdatakontraktet: DST-trädet, en .md, _index.jsonl och vägen från träff till original](docs/diagrams/utdata.svg)

Kontraktet (fullständigt i [docs/kontrakt/utdata.md](docs/kontrakt/utdata.md))
är ett publikt gränssnitt mot sökskillen och ändras bara med höjt `schema` i `_index.jsonl`.
Lägesmarkörerna är `page=` (PDF, TIFF), `slide=` (PPTX) och `sheet=` (XLSX); läget för en
träff på rad *n* är **närmaste markör ovanför**. Filer som inte kan konverteras får ändå
en `.md` (`status: "unsupported"` eller `"failed"`) med förklaring, så att de syns i
sökningar på filnamn.

Exempel (`presentationer/Projektöversikt.pptx.md`, profilen `cpu`, förkortat):

````markdown
---
id: "tzgxmphe0j1jkhdz29413x9nv8"
source_path: "presentationer/Projektöversikt.pptx"
source_url: "file://filserver.example/projekt/presentationer/Projekt%C3%B6versikt.pptx"
filetype: "pptx"
title: "Projektöversikt Norrsken"
slides: 5
source_size: 39264
source_mtime: "2026-12-10T18:49:13Z"
source_sha256: "8eeb9ecfea9d9a190d4ab6ad6aee50a144a94f7986e835eb219667b5bd2bdc06"
route: "native"
backend: "rs"
versions:
  "docling_document": "1.12.0"
  "docmirror": "0.1.0"
converted_at: "2026-12-10T18:49:20Z"
status: "ok"
status_reason: null
assets:
  - "qx2hjajcckk8r0yhrje0d1rwzg"
---

> Källa: [Projektöversikt.pptx](<file://filserver.example/projekt/presentationer/Projekt%C3%B6versikt.pptx>) · PPTX · 5 bilder · ändrad 2026-12-10 · konverterad 2026-12-10

<!-- docmirror:loc slide=1 -->

# Projektöversikt Norrsken
…
<!-- docmirror:loc slide=3 -->

# Organisation

![Bild 1](../_assets/qx/qx2hjajcckk8r0yhrje0d1rwzg.png)
<!-- docmirror:image-text qx2hjajcckk8r0yhrje0d1rwzg -->
Styrgrupp
Projektledare Ylva Ängström
Arbetsgrupp IT | Arbetsgrupp Juridik | Referensgrupp Brukare
<!-- /docmirror:image-text -->

<!-- docmirror:loc slide=4 -->
…
````

Namnen i organisationsschemat finns bara i bilden; OCR-texten gör dem sökbara. I
profilen `gpu` blir schemat en SVG (`.svg` i stället för `.png`) med samma textblock.

### Från träff till original

```sh
cd /srv/projekt-md
# 1. Sök (skiftlägesokänsligt) och visa radnummer
rg -n -i 'styrgrupp' --glob '*.md' --glob '!_assets/**'
# 2. Läget: närmaste lägesmarkör ovanför träffraden (här rad 45: slide=3)
head -n 45 'presentationer/Projektöversikt.pptx.md' | rg 'docmirror:loc' | tail -n 1
# 3. Originalet: source_url (eller source_path) ur frontmatter
rg -m1 '^source_url:' 'presentationer/Projektöversikt.pptx.md'
# Text som bara finns i en bild: blocket image-text pekar ut assetet
rg -n -A3 'docmirror:image-text' 'presentationer/Projektöversikt.pptx.md'
# Vilka dokument använder en viss bild (id ur länken eller blocket)?
rg -l 'qx2hjajcckk8r0yhrje0d1rwzg' --glob '*.md'
```

En LLM citerar en träff som `<source_url> (sida N | bild N | blad "X")`, vilket är exakt
vad `docmirror evaluate` kontrollerar för varje testfråga.

## Utvärdering

`docmirror evaluate SRC DST` kör `convert` och skriver en rapport utanför `DST`:
genomströmning per filtyp, statusfördelning, SVG-statistik, hur mycket bildtext som
blev `<text>` i SVG:erna, original bredvid renderad SVG, och sök- och spårbarhetstestet
(varje fråga i `questions.jsonl` måste hittas med rätt källa och läge).

```sh
docker compose --profile cpu run --rm \
  -v ./tests/fixtures/questions.jsonl:/config/questions.jsonl:ro \
  docmirror-cpu evaluate /src /dst --force --report-label cpu --fail-under 0.9
```

Rapporter från release-kontrollen: [reports/](reports/) (profilerna `cpu` och `mock`, och
riktig Granite 500M på CPU i `cpu-vlm`; SVG-måtten med riktig modell kräver GPU eller
`cpu-svg`).

## Utveckling

Allt bygge, test och lint körs i containrar; ingen lokal Rust- eller Python-installation.

```sh
git config --local core.hooksPath .githooks          # pre-commit: lint + test i container
docker compose --profile dev run --rm fmt            # cargo fmt
docker compose --profile dev run --rm lint           # fmt --check + clippy -D warnings
docker compose --profile dev run --rm test           # cargo test --locked
docker compose --profile dev run --rm itest          # mot riktig docling-rs-serve
docker compose --profile mock run --rm itest-mock    # VLM/SVG-vägen mot mockar
docker build -f docker/docmirror.Dockerfile --target runtime -t docmirror:dev .
```

Kodkonventioner, moduler och beslut: [AGENTS.md](AGENTS.md) (routning till [docs/utveckling/kodkonventioner.md](docs/utveckling/kodkonventioner.md), [crates/docmirror/docs/moduler.md](crates/docmirror/docs/moduler.md) och [docs/beslut/](docs/beslut/README.md)). Testkorpusen:
[tests/fixtures/README.md](tests/fixtures/README.md). Byggstegen och kontrollkedjan
(pre-commit, CI, release-check, release-agenten) i bild:
[docs/arkitektur.md](docs/arkitektur.md#bygge-test-och-release).

## Release

```sh
scripts/release-check.sh            # [--allow-dirty] [--gpu] [--cpu-models] [--with-svg-worker] [--update-reports]
```

Skriptet (bara docker, compose och git; Git Bash eller Linux) kör i ordning: ren
arbetskopia och incheckad `Cargo.lock`, `compose config` för alla profiler, bygge av
`lint`, `test`, `runtime` och `mock-openai` med kontroll att runtime-avbilden saknar skal,
integrationstesterna, end-to-end i profilen `cpu` (alla frågor träffar, andra körningen
konverterar 0 filer, `--force`, invarianterna) och i profilen `mock` (`MOCK_SVG=ok` och
`broken`), och valfritt svg-worker-bygget, GPU-testerna och (`--cpu-models`) profilen
`cpu-vlm` med riktig Granite 500M på CPU. Det stannar vid första fel
och skriver en sammanfattning till `<tmp>/release-check-summary.md`.

Själva releasen görs av release-agenten [`.claude/agents/release.md`](.claude/agents/release.md):
den kör skriptet, kontrollerar version och `CHANGELOG.md`, skapar taggen `v<version>` och
en GitHub-release, och släpper aldrig om något är rött. Ändringar: [CHANGELOG.md](CHANGELOG.md).

## Kända begränsningar

- **Ingen körning på NVIDIA-GPU ännu.** `granite-vlm` och `svg-worker` är definierade,
  låsta och byggda men bara verifierade mot mockar. Öppet: `gpu_live_granite` och
  `gpu_live_svg` (`scripts/release-check.sh --gpu`), GPU-minnesfördelningen (0,30 + 0,55),
  att vLLM godtar `fine_route` och `top_k: 0`, tider per sida och per SVG, och
  utvärderingen med riktiga modeller (500M mot 2B, andel bildtext som `<text>`).
- **Svenska i Granite Docling V2** är inte i modellkortet. 500M på CPU läste det skannade
  avtalet i korpusen ordagrant (å, ä, ö), men mer är inte prövat. Fristående bilder går
  därför alltid native med Tesseract `swe`.
- **`py`-backenden** är testad mot mock, inte mot en körande `docling-serve`.
- **Bildklassificeringen** (diagram/foto) är kalibrerad på syntetiska bilder.
- Ingen realtidsuppdatering (inotify); körningen är ett batchjobb.

Hela listan: [docs/oppna-fragor.md](docs/oppna-fragor.md).

## Behörigheter

`DST` ska ha **samma eller snävare åtkomst än `SRC`**. Markdown-filerna innehåller all
text ur originalen, och `_assets/` delas mellan dokument, så den som kan läsa `DST` kan läsa
allt innehåll i `SRC`. PoC:n förutsätter en källkatalog med enhetliga rättigheter; använd
`exclude` eller `.docmirror-ignore` för det som inte ska speglas. Källträdet monteras
skrivskyddat och skrivs aldrig.

## Licens

[MIT](LICENSE). Runtime-avbilden innehåller licenstexterna för alla inlänkade
tredjepartscrates i `/licenses/THIRD-PARTY-LICENSES.txt` (genererad med cargo-about,
[about.toml](about.toml)). Docling, vLLM, Granite Docling och Unlimited-SVG körs som
separata avbilder under sina egna licenser.
