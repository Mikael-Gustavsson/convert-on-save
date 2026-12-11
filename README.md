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
> NVIDIA-GPU (Granite Docling V2 och Unlimited-SVG) är definierade men inte körda på GPU;
> se [Kända begränsningar](#kända-begränsningar).

## Arkitektur

All körning sker i containrar via [`compose.yaml`](compose.yaml). `docmirror` är en
statiskt länkad Rust-binär i en tom avbild (`FROM scratch`, cirka 16 MB, användare
65532) som bara pratar HTTP; all ML körs i egna containrar.

| Tjänst | Ansvar | GPU |
|---|---|---|
| `docmirror` (`-cpu`, `-py`, `-mock`) | Crawl, routing, hashning, HTTP-anrop, SVG-validering, skrivning, index, journal, loggar, utvärdering | Nej |
| `docling` | Dokumentkonvertering (native och VLM-väg), bildextraktion och -klassificering, OCR (Tesseract `swe`). `docling-rs-serve` 2.100.1 | Nej |
| `docling-py` | Alternativ backend: Python-`docling-serve` (profilen `docling-py`) | Nej |
| `granite-vlm` | Granite Docling V2 (500M eller 2B) i vLLM v0.35.0, för skannade PDF:er | Ja |
| `svg-worker` | Unlimited-SVG i vLLM v0.33.0 (patchad vid build), ritar om diagram som SVG | Ja |
| `fetch-models` | Engångsjobb: laddar ner låsta modellrevisioner till volymen `models` | Nej |
| `mock-granite`, `mock-svg` | OpenAI-kompatibla mockar av de två GPU-tjänsterna (profilen `mock`) | Nej |

Nätverket `backend` är internt (ingen utgående trafik); bara `fetch-models` når internet.

```
crawl /src ─► router ─► docling (native | VLM via granite-vlm)
                │              └─► DoclingDocument + bilder
                ├─► fristående bild ─► docling (OCR) + bildflöde
                └─► okänt format ─► unsupported (.md med förklaring)
bildflöde: storlekströskel ─► klassificering (diagram/foto) ─► dedup
          ─► svg-worker (diagram) ─► validering ─► _assets/<xx>/<id>.svg
                                  └─ foto eller misslyckad SVG ─► originalraster
skrivning: .md (atomiskt) ─► journal (/state) ─► _index.jsonl (atomisk snapshot)
```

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
| Miljö (`DOCMIRROR_*`) och flaggor | Överstyr filen: `DOCMIRROR_SOURCE_URL_BASE`, `DOCMIRROR_NO_VLM`, `DOCMIRROR_NO_SVG`, `DOCMIRROR_VLM_MODEL`, `DOCMIRROR_DOCLING_BACKEND`, `DOCMIRROR_LOG_FORMAT`, `DOCMIRROR_LOG_LEVEL` |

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
| `fetch-models` | `docker compose --profile fetch-models run --rm fetch-models` | Laddar ner modellvikterna (en gång, kräver internet) |
| `dev` | `docker compose --profile dev run --rm test` | Verktygskedjan i container: `fmt`, `lint`, `test`, `itest`, `fixtures` |

Kombinera inte `gpu`/`cpu` med `docling-py`, och inte `gpu` med `mock` (samma
nätverksnamn). `gpu` kräver NVIDIA Container Toolkit och att `fetch-models` har körts.

## Drift: nattlig körning

`docmirror` är ett batchjobb. Kör det nattligt; varje körning tar bara det som ändrats.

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

```
DST/
├── _index.jsonl                    # metadata per dokument och bild (aldrig text)
├── _assets/3f/3fq7….svg            # alla bilder, slumpade id:n, delas mellan dokument
├── avtal/Avtal 2024 – leverantör.pdf.md
├── presentationer/Projektöversikt.pptx.md
└── …                               # en .md per källfil, speglad katalogstruktur
```

Kontraktet (fullständigt i [AGENTS.md avsnitt 3](AGENTS.md#3-utdatakontrakt-invarianter-som-aldrig-får-brytas))
är ett publikt gränssnitt mot sökskillen och ändras bara med höjt `schema` i `_index.jsonl`:

- **Frontmatter** (YAML) med id, `source_path`, `source_url`, filtyp, antal sidor/bilder/blad,
  storlek, mtime, SHA-256, väg (`native`/`vlm`), versioner, `status` och asset-id:n.
- **Källrad** direkt efter frontmatter, med länk till originalet.
- **Lägesmarkörer** på egen rad: `<!-- docmirror:loc page=3 -->` (PDF, TIFF),
  `slide=7` (PPTX), `sheet="Budget 2025"` (XLSX). Läget för en träff på rad *n* är
  **närmaste markör ovanför**.
- **Bilder** länkas relativt (`../_assets/…`) och följs av bildens text i ett block
  `<!-- docmirror:image-text <id> -->` … `<!-- /docmirror:image-text -->`.
- Filer som inte kan konverteras får ändå en `.md` (`status: "unsupported"` eller
  `"failed"`) med förklaring, så att de syns i sökningar på filnamn.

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

Rapporter från release-kontrollen: [reports/](reports/) (profilen `cpu` och `mock`; de
riktiga VLM- och SVG-måtten kräver GPU).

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

Kodkonventioner, moduler och beslut: [AGENTS.md](AGENTS.md). Testkorpusen:
[tests/fixtures/README.md](tests/fixtures/README.md).

## Release

```sh
scripts/release-check.sh            # [--allow-dirty] [--gpu] [--with-svg-worker] [--update-reports]
```

Skriptet (bara docker, compose och git; Git Bash eller Linux) kör i ordning: ren
arbetskopia och incheckad `Cargo.lock`, `compose config` för alla profiler, bygge av
`lint`, `test`, `runtime` och `mock-openai` med kontroll att runtime-avbilden saknar skal,
integrationstesterna, end-to-end i profilen `cpu` (alla frågor träffar, andra körningen
konverterar 0 filer, `--force`, invarianterna) och i profilen `mock` (`MOCK_SVG=ok` och
`broken`), och valfritt svg-worker-bygget och GPU-testerna. Det stannar vid första fel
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
- **Svenska i Granite Docling V2** är okänd (inte i modellkortet). Fristående bilder går
  därför alltid native med Tesseract `swe`.
- **`py`-backenden** är testad mot mock, inte mot en körande `docling-serve`.
- **Bildklassificeringen** (diagram/foto) är kalibrerad på syntetiska bilder.
- Ingen realtidsuppdatering (inotify); körningen är ett batchjobb.

Hela listan: [AGENTS.md avsnitt 7](AGENTS.md#7-öppna-frågor--beslut).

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
