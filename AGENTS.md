# AGENTS.md – docmirror

Instruktioner för agenter och utvecklare. Underlag: `specifikation.md` (uppdraget), `docs/PRD.md` (krav och arbetspaket) och `docs/steg0-*.md` (verifierade API-fakta och versionslåsningar). Vid konflikt gäller `specifikation.md`; avvikelser från den kräver beslut och förs in under "Öppna frågor / beslut" nedan.

## 1. Syfte

`docmirror` speglar ett skrivskyddat källträd till ett målträd med en Markdown-fil per källfil, så att en LLM kan hitta och citera allt ett projekt har producerat med standardverktyg (`rg`, `grep`, `find`, `cat`), utan vektordatabas och utan RAG. Text i bilder, tabeller och diagram ska bli sökbar text, och varje träff ska kunna härledas till originalfilen och helst till sida, bild eller blad. Diagram och ritningar vektoriseras till SVG med Unlimited-SVG; foton behålls som raster.

## 2. Arkitektur

### Containrar (`compose.yaml`)

| Tjänst | Ansvar | Avbild | GPU |
|---|---|---|---|
| `docmirror` (`-cpu`, `-py`) | Crawl, routing, hashning, HTTP-anrop, SVG-validering, skrivning, index, journal, loggar, utvärdering | Egen, Rust, statisk musl-binär, `FROM scratch`, `USER 65532:65532` | Nej |
| `docling` | Dokumentkonvertering (native och VLM-väg), bildextraktion, bildklassificering, OCR | `ghcr.io/docling-project/docling-rs-serve:2.100.1@sha256:841d0052…` | Nej (CPU-avbild) |
| `docling-py` | Alternativ backend (profil `docling-py`) | `quay.io/docling-project/docling-serve-cpu:v1.41.0@sha256:01150ae3…` | Nej |
| `granite-vlm` | Granite Docling V2 bakom OpenAI-kompatibelt API | `vllm/vllm-openai:v0.35.0@sha256:626d4b15…` | Ja |
| `svg-worker` | Unlimited-SVG bakom OpenAI-kompatibelt API | Egen, `docker/svg-worker.Dockerfile` på `vllm/vllm-openai:v0.33.0@sha256:d825baf9…` + processor-patch vid build | Ja |
| `fetch-models` | Engångsjobb: laddar ner låsta modellrevisioner till volymen `models` | `vllm/vllm-openai:v0.35.0` | Nej |
| `mock-granite`, `mock-svg` | Profilen `mock`: OpenAI-kompatibla mockar av `granite-vlm`/`svg-worker` (nätverksalias med samma namn) | Egen, `crates/mock-openai`, `FROM scratch` (steget `mock-openai` i `docker/docmirror.Dockerfile`, 1,3 MB) | Nej |
| `granite-cpu` | Profilen `cpu-vlm`: Granite Docling V2 på CPU (transformers 5.23.0), nätverksalias `granite-vlm` | Egen, `docker/granite-cpu.Dockerfile` på `python:3.12-slim@sha256:5b5fe805…`, `USER 65532:65532`, skrivskyddad | Nej |
| `granite-cpu-vllm` | Profilen `cpu-vlm-vllm`: Granite i vLLM:s CPU-avbild, alias `granite-vlm` | `vllm/vllm-openai-cpu:v0.35.0-x86_64@sha256:5af55dea…` | Nej |
| `svg-cpu` | Profilen `cpu-svg`: Unlimited-SVG på CPU (transformers 4.46.3), alias `svg-worker` | Egen, `docker/svg-cpu.Dockerfile` (som `granite-cpu`) | Nej |
| `docmirror-cpu-vlm`, `docmirror-cpu-svg`, `docmirror-remote`, `docling-remote` | docmirror och docling för profilerna `cpu-vlm`/`cpu-vlm-vllm`, `cpu-svg` och `remote` (WP10) | Som `docmirror` respektive `docling` | Nej |
| `docmirror-watch`, `-watch-cpu`, `-watch-cpu-vlm`, `-watch-mock` | `docmirror watch /src /dst` som långlivad tjänst (`restart: unless-stopped`, hälsokontroll `healthcheck --watch`) i profilerna `gpu`, `cpu`, `cpu-vlm`/`cpu-vlm-vllm`, `mock` (WP11) | Som `docmirror` | Nej |
| `docmirror-watch-live`, `itest-watch` | Profilen `mock`: levande bevakningstest (SRC på namngiven volym, DST på tmpfs-volym ägd av 65532) | `docmirror` respektive verktygskedjan | Nej |

`GRANITE_MODEL=500m|2b` (standard `500m`) styr `granite-vlm` (repo, låst revision, flaggor i ett startskript), `docling` (`DOCLING_RS_VLM_MODEL`, fin väg) och `docmirror` (`DOCMIRROR_VLM_MODEL` = `--model`).

Nätverk: `backend` är `internal: true` (ingen utgående trafik); `egress` används bara av `fetch-models` och `remote` bara av `docmirror-remote`/`docling-remote` (profilen `remote`). Volymer: `models` (vikter, delas av GPU-tjänsterna, som körs med `HF_HUB_OFFLINE=1`), `state` (journal, loggar, rapporter, cache), samt bind-monteringar `/src:ro` och `/dst`.

**Varför `docmirror` bara pratar HTTP och är `FROM scratch`:** all ML (Docling, ONNX, vLLM) ligger i egna containrar bakom HTTP. `docmirror` länkar därför inte in någon ML-runtime eller C-bibliotek och kan byggas som en statisk binär utan skal, pakethanterare eller libc i avbilden. Det ger en liten avbild med minimal attackyta, utbytbara backends (`docling.backend = "rs" | "py"`) och mockbara gränssnitt i testerna. Konsekvens: hälsokontrollen är ett eget underkommando, `docmirror healthcheck`, eftersom avbilden saknar curl.

### Moduler (`crates/docmirror/src/`)

| Modul | Ansvar | WP |
|---|---|---|
| `cli` | `clap`-gränssnitt: `convert`, `evaluate`, `check`, `watch`, `healthcheck [--watch]` | 1, 9, 11 |
| `config` | Typad konfiguration (TOML + standardvärden + överstyrning från miljö/CLI), validering | 1 |
| `paths` | NFC, kollisioner (`~<6 tecken>`), reserverade namn, `SRC` som sökväg/`file://`, relativa länkar, `source_url` | 3 |
| `index` | `_index.jsonl`, journal, avstämning, ID-generering | 3 |
| `fsio` | Atomisk skrivning (temporärfil + `fsync` + `rename`), städning av temporärfiler, SHA-256 | 3 |
| `crawler` | Rekursiv crawl, dolda filer, temp-filer, `exclude`, `.docmirror-ignore` | 4 |
| `router` | native / VLM / unsupported, omroutning av skannat (`refine_route`) | 4, 6 |
| `model` | Mellanmodellen `ConvertedDocument` (block, lägen, bilder) som alla konverterare ger | 4 |
| `converters` | `Converter`-trait, `ConverterRegistry`, `UnsupportedConverter`, `MockConverter` | 4, 5, 6 |
| `text` | Textnormalisering (`normalize`, `paragraph`, `table_cell`, `dehyphenate`), varje regel styrs av `[normalize]` | 4, 5 |
| `writer` | Atomisk skrivning, frontmatter, källrad, markörer, bildtextblock, relativa länkar | 4, 5 |
| `pipeline` | `convert`: index, avstämning, crawl, beslut, samtidig konvertering, borttagning, sammanfattning | 4 |
| `invariants` | `invariants::check(dst)`: kontroll av `DST`-invarianterna (tester, release-kontroll) | 4 |
| `logging` | `tracing` till stdout och körlogg `<state>/logs/run-<tid>.jsonl` | 4 |
| `clients::http` | Gemensamt HTTP-lager: reqwest (rustls/ring), tidsgräns, omförsök med backoff, semafor per tjänst | 5 |
| `clients::openai` | `GET {base}/models` och kontrollen att rätt modell serveras (`granite-vlm`) | 6 |
| `clients::docling` | Klient `rs`/`py` mot Docling, `DoclingConverter` (native och VLM), hälsokontroll; `schema` (serde-modell av DoclingDocument), `mapper` (DoclingDocument → mellanmodellen) | 5 |
| `clients::svg` | Klient mot `svg-worker`: `chat.completions` som Unlimited-SVG:s `infer_vllm.py`, modellkontroll | 7 |
| `images` | `ImageProcessor`-söm, `RasterProcessor` (format, dimensioner, tröskel, dedup), `multipage` (flersidig TIFF → PNG per sida), `classify` (diagram/foto), `preprocess` (Unlimited-SVG:s förbehandling), `vector::SvgProcessor` (dedup, `svg-worker`, omförsök, reserv) | 4, 5, 7 |
| `svg_validate` | Extraktion (`<svg\b.*?</svg>`), XML-validering, `<svg>`-rot, storleksgräns, `<metadata>` | 7 |
| `evaluate` | `evaluate SRC DST`: `convert` i processen per kombination (backend × modell), `Recorder` (originalraster för vektorassets); `questions` (sök- och spårbarhetstestet, delas med testerna), `metrics` (status, SVG-statistik, bildtext som `<text>`, fakta per `.md`), `render` (`resvg` SVG → PNG), `report` (Markdown) | 8 |
| `watch` | `watch SRC DST` (WP11): loop runt `pipeline::run_until`; `scheduler` (ren tillståndsmaskin: polltidur, debounce, sammanslagning, uppskjutna filer, full avstämning), `events` (inotify i egen tråd), `mountinfo` (filsystemstyp → inotify ja/nej), `tz` (POSIX TZ, nästa klockslag), `status` (`watch-status.json`, hälsokontroll) | 11 |

### Dataflöde

```
crawl /src ─► router ─► docling (native | VLM via granite-vlm)
                │              └─► DoclingDocument-JSON + bilder (PNG som data-URI)
                ├─► fristående bild ─► docling (OCR/VLM-text) + bildflöde
                └─► okänt format ─► unsupported
bildflöde: storlekströskel ─► klassificering ─► dedup (bild-SHA-256 mot index)
          ─► svg-worker (diagram) ─► validering ─► _assets/*.svg
                                  └─ foto eller misslyckad SVG ─► originalraster ─► _assets/*.<ext>
skrivning: .md (atomiskt) ─► journal (/state) ─► _index.jsonl (atomisk snapshot)
```

## 3. Utdatakontrakt (invarianter som aldrig får brytas)

Formatet för källrad, lägesmarkörer, bildtextblock och index är ett **publikt gränssnitt** mot sökskillen. Det får bara ändras med versionshöjning av `schema` i `_meta`-posten i `_index.jsonl`.

1. **Källträdet skrivs aldrig.** `/src` monteras `:ro`.
2. **`DST` innehåller bara** `_index.jsonl` i roten, bildfiler under `_assets/<två första tecknen i id>/<id>.<ext>`, `.md`-filer i det speglade trädet och kataloger. Inga loggar, manifest, kvarlämnade temporärfiler eller bildfiler utanför `_assets/`.
3. **En `.md` per källfil**, namngiven `<originalnamn inkl. ändelse>.md`, i speglad katalogstruktur. Även filer som inte kan konverteras får en `.md` (frontmatter, källrad, förklaring). Undantagna filer (`exclude`, `.docmirror-ignore`) får ingen `.md` och ingen indexpost, och tidigare utdata för dem tas bort.
4. **Reserverade namn** i `DST`-roten: `_index.jsonl`, `_assets/`. Finns de i `SRC`-roten avbryts körningen innan något skrivs.
5. **Sökvägar normaliseras till NFC.** Kollision efter NFC eller (med `case_insensitive_target = true`) skiftlägesfri jämförelse: den andra i sorterad ordning får `~<6 första tecknen i dokumentets id>` före `.md`. Kollisionen loggas och syns i indexet.
6. **Frontmatter** (YAML) först i varje `.md`: dokument-id, `source_path` (exakt som på disk), `source_url`, filtyp, antal sidor/bilder/blad, storlek, mtime, SHA-256, `route` (`native`/`vlm`), Docling-backend, modell- och verktygsversioner, `converted_at`, `status` (`ok`/`partial`/`unsupported`/`failed`), asset-id:n i dokumentordning.
7. **Källrad** direkt efter frontmatter, URL-kodad länk:
   `> Källa: [avtal-2024.pdf](<source_url>) · PDF · 12 sidor · ändrad 2026-11-02 · konverterad 2026-12-10`
   `source_url` = `source_url_base` + `source_path`; saknas basen används `source_path` och en varning loggas.
8. **Lägesmarkörer** på egen rad: `<!-- docmirror:loc page=3 -->`, `<!-- docmirror:loc slide=7 -->`, `<!-- docmirror:loc sheet="Budget 2025" -->`, `<!-- docmirror:loc part="bilaga.pdf" -->`. PDF/skannat/flersidig TIFF: `page=`; PPTX: `slide=`; XLSX: `sheet=`; DOCX och HTML: inga sidmarkörer. **Regel för konsumenten: läget för en träff på rad *n* är den närmaste markören ovanför rad *n*.**
9. **Bildlänkar är relativa** (`../_assets/3f/3fq7….svg`) och följs av bildens text, om någon finns:
   ```
   <!-- docmirror:image-text <id> -->
   …text…
   <!-- /docmirror:image-text -->
   ```
10. **ID:n**: 128 slumpbitar (CSPRNG), 26 tecken gemen Crockford base32. Tilldelas en gång och återanvänds; härleds aldrig från sökväg eller innehåll.
11. **`_index.jsonl`**: en JSON-post per rad med `key` och `type` (`meta`, `doc`, `asset`), sorterad på `type` och sedan `key`. Bara metadata, aldrig extraherad text. Den enda sanningskällan för vad som är publicerat. Skrivs om atomiskt (temporärfil i samma katalog + rename) vid kontrollpunkter och vid körningens slut; ändringar däremellan går till en append-only-journal i `/state`.
12. **Varje asset-id** som någon `.md` refererar till finns både som fil och som `asset`-post; varje `doc`-post pekar på en befintlig `.md`.
13. **Temporärfiler** skrivs i målfilens katalog med prefixet `.docmirror-tmp-` och städas vid start.
14. **SVG** får `<metadata>` med asset-id och `docmirror`-version, men aldrig källa. Rasterbilder lämnas byte för byte orörda.
15. **Åtkomst:** `DST` ska ha samma eller snävare åtkomst än `SRC` (assets delas mellan dokument).

## 4. Kommandon (allt i containrar)

**Agenten får inte anta eller installera en lokal Rust- eller Python-verktygskedja.** Det enda som krävs på värden är Docker (med BuildKit och compose v2) eller Podman.

Engångsinställningar per klon:

```sh
git config --local core.hooksPath .githooks   # pre-commit kör lint + test i container
cp .env.example .env                          # sätt SRC_PATH, DST_PATH, SOURCE_URL_BASE
```

Utveckling (profilen `dev`, källkoden bind-monterad på `/work`, cargo-cache i namngivna volymer):

```sh
docker compose --profile dev run --rm fmt      # cargo fmt --all (skriver i källträdet)
docker compose --profile dev run --rm lint     # cargo fmt --check + clippy -D warnings
docker compose --profile dev run --rm test     # cargo test --locked
```

Samma kontroller som flerstegsbygge (det som pre-commit och CI kör):

```sh
docker build -f docker/docmirror.Dockerfile --target lint .
docker build -f docker/docmirror.Dockerfile --target test .
docker build -f docker/docmirror.Dockerfile --target runtime -t docmirror:dev .
docker run --rm docmirror:dev --help
docker run --rm docmirror:dev healthcheck      # kod 0 om konfigurationen går att läsa och är giltig
docker compose build docmirror                 # samma runtime-avbild via compose
```

Uppdatera `Cargo.lock` (t.ex. efter ändrade beroenden):

```sh
docker compose --profile dev run --rm test cargo update --workspace
```

Körning per profil:

```sh
# Modellvikter (en gång, kräver internet; enda tjänsten på nätverket egress)
docker compose --profile fetch-models run --rm fetch-models

# gpu: docling + granite-vlm + svg-worker
docker compose --profile gpu run --rm docmirror convert /src /dst [--model 500m|2b] [--force] [--force-svg] [--prune] [--dry-run]

# cpu: bara docling på CPU; --no-vlm och --no-svg är implicita (DOCMIRROR_NO_VLM/NO_SVG)
docker compose --profile cpu run --rm docmirror-cpu convert /src /dst

# docling-py: Python-docling-serve i stället för Rust-porten (CPU, ingen VLM/SVG)
docker compose --profile docling-py run --rm docmirror-py convert /src /dst

# Utvärdering (FR-21): convert i processen + rapport <state>/reports/eval-<datum>.md
# och bilder i eval-<datum>/ (utanför DST). Frågor: --questions eller /config/questions.jsonl.
docker compose --profile cpu run --rm -v ./tests/fixtures/questions.jsonl:/config/questions.jsonl:ro \
  docmirror-cpu evaluate /src /dst [--force] [--report-dir DIR] [--note TEXT] [--fail-under 0.9]
# 500M mot 2B: en körning per GRANITE_MODEL (granite-vlm serverar en modell åt gången)
GRANITE_MODEL=2b docker compose --profile gpu run --rm docmirror evaluate /src /dst --force --note "2B"
docker compose --profile cpu run --rm docmirror-cpu evaluate /src /dst --no-convert   # bara analys


# Bevakning (WP11): långlivad tjänst i stället för nattlig timer (README, "Drift")
docker compose --profile cpu up -d docmirror-watch-cpu            # gpu: docmirror-watch, mock: docmirror-watch-mock
docker compose --profile cpu run --rm docmirror-cpu watch /src /dst [--poll-interval SECS] [--settle SECS] [--events auto|on|off] [--no-prune] [--discard-journal]
docker compose --profile cpu exec docmirror-watch-cpu /docmirror healthcheck --watch

# Validera compose-filen per profil
docker compose --profile gpu config -q
```

Integrationstester mot riktig `docling-rs-serve` (CPU) är `#[ignore]` och heter `docling_live_*`; tjänsten `itest` startar `docling` (profilen `dev`) och kör dem:

```sh
docker compose --profile dev run --rm itest   # cargo test -- --ignored docling_live, DOCLING_URL=http://docling:5001
docker compose --profile dev down             # stoppar docling igen
```

Invarianterna för ett befintligt `DST` kontrolleras med runtime-avbilden: `docker compose --profile cpu run --rm --no-deps docmirror-cpu check /dst` (slutkod 0 = inga brott, 1 = brott; brotten listas i JSON-raden `{"check":…}`). Samma kontroll som test: `docker compose --profile dev run --rm -v <DST>:/e2e:ro -e DOCMIRROR_CHECK_DST=/e2e test cargo test --locked --test docling_live -- --ignored check_dst_from_env`.

Frågekontrollen (`questions.jsonl`, samma implementation som `evaluate`: sökord skiftlägesokänsligt på samma rad i alla `.md`, källa ur frontmatter, läge ur närmaste markör) och invarianterna mot ett befintligt `DST`; `DOCMIRROR_EXPECT_MISSES=q06,q07` godtar namngivna missar (t.ex. i profilen `mock`, där mock-VLM:en ersätter den skannade PDF:ens text):

```sh
docker compose --profile dev run --rm -v <DST>:/e2e:ro -e DOCMIRROR_CHECK_DST=/e2e test \
  cargo test --locked --test docling_live -- --ignored questions_from_env --nocapture
```

Profilen `mock` (VLM- och SVG-vägen utan GPU; `docling` mot `mock-granite`):

```sh
docker compose --profile mock build                              # docmirror + mock-openai
docker compose --profile mock run --rm docmirror-mock convert /src /dst
docker compose --profile mock run --rm itest-mock                # vlm_mock_live + svg_mock_live (riktig docling-rs → mockar)
MOCK_SVG=broken docker compose --profile mock up -d --force-recreate mock-svg
MOCK_SVG=broken docker compose --profile mock run --rm itest-mock # svg_mock_live: vector_failed-raster, partial
docker compose --profile mock logs mock-granite                  # JSON-rad per anrop (model, prompt, temperature, max_tokens …)
docker compose --profile mock down
docker compose --profile mock config -q
```

Antal SVG-anrop: `docker compose --profile mock logs --no-log-prefix mock-svg | grep -c '"event":"chat"'`.

Levande bevakningstest (WP11, profilen `mock`; `docmirror-watch-live` bevakar en namngiven volym, `itest-watch` skapar/ändrar/tar bort filer från en annan container och mäter tiden till `DST`):

```sh
docker compose --profile mock run --rm itest-watch                                  # inotify (standard)
WATCH_EVENTS=off WATCH_POLL_SECS=5 docker compose --profile mock up -d --wait --force-recreate docmirror-watch-live
WATCH_EXPECT=polling WATCH_MAX_LATENCY_SECS=15 docker compose --profile mock run --rm --no-deps itest-watch
docker compose --profile mock down && docker volume rm docmirror_watch-live-src docmirror_watch-live-dst docmirror_watch-live-state   # inte down -v: det tar även bort state och cargo-volymerna
```

`svg-worker`-avbilden (bara bygget går att prova utan GPU; basavbilden är cirka 10 GB):

```sh
docker build -f docker/svg-worker.Dockerfile -t docmirror-svg-worker:local docker
docker compose --profile gpu build svg-worker
```

`mock-openai` styrs med `MOCK_MODE=granite|svg`, `MOCK_SERVED_MODEL`, `MOCK_SVG=ok|broken|huge|first-broken-then-ok` (i compose `MOCK_SVG` från `.env`), `MOCK_HUGE_BYTES` och `MOCK_DOCLANG_FILE` (eget DocLang-svar). Kombinera inte `mock` med `gpu`.

GPU-beroende integrationstester är `#[ignore]` och körs uttryckligen på en GPU-maskin. `gpu_live_granite` (riktig `granite-vlm`, skannad PDF via VLM):

```sh
docker compose --profile gpu up -d docling granite-vlm
docker compose --profile dev run --rm --no-deps -e DOCLING_URL=http://docling:5001 \
  -e VLM_URL=http://granite-vlm:8000/v1 -e DOCMIRROR_VLM_MODEL=500m itest \
  cargo test --locked --test vlm_live -- --ignored gpu_live_granite --nocapture
```

Release-kontroll (PRD avsnitt 10; release-agenten `.claude/agents/release.md` kör den före tagg och GitHub-release):

```sh
scripts/release-check.sh [--allow-dirty] [--gpu] [--cpu-models] [--watch] [--with-svg-worker] [--update-reports] [--keep] [--verbose]
# sammanfattning: <tmp>/release-check-summary.md, loggar: <tmp>/logs/<steg>.log
```

### Konfiguration

`config.toml` i projektroten är en dokumenterad exempelfil som exakt motsvarar standardvärdena (kontrolleras av ett enhetstest). Den monteras på `/config/config.toml`. Prioritet: standardvärden < fil < miljövariabler (`DOCMIRROR_CONFIG`, `DOCMIRROR_SOURCE_URL_BASE`, `DOCMIRROR_NO_SVG`, `DOCMIRROR_NO_VLM`, `DOCMIRROR_VLM_MODEL` (`--model`), `DOCMIRROR_VLM_URL`, `DOCMIRROR_SVG_URL`, `DOCMIRROR_SVG_TIMEOUT_SECS`, `DOCMIRROR_DOCLING_BACKEND`, `DOCMIRROR_LOG_FORMAT`, `DOCMIRROR_LOG_LEVEL`, `DOCMIRROR_WATCH_EVENTS` (`watch --events`), `TZ` (tidszon för `watch.full_reconcile_at`, POSIX-sträng); API-nycklar bara ur miljön: `DOCMIRROR_VLM_API_KEY`, `DOCMIRROR_SVG_API_KEY`) och CLI-flaggor.

`docmirror healthcheck` läser konfigurationen (uttrycklig `--config` måste finnas; annars `/config/config.toml` om den finns, annars standardvärden), validerar den, skriver `ok` och avslutar med kod 0. Vid fel loggas orsaken och koden blir 1.

`docmirror healthcheck --watch` kontrollerar dessutom statusfilen från `watch` (`watch.status_file`, standard `<state_dir>/watch-status.json`): kod 1 om den saknas, om `watch` har stoppat eller om hjärtslaget är äldre än `stale_after_secs` (3 × pollintervallet, minst 300 s).

Avsnittet `[watch]` i `config.toml`: `poll_interval_secs` (60), `settle_secs` (10), `events` (`auto`|`on`|`off`), `event_debounce_ms` (2000), `full_reconcile_at` (`"03:00"` eller `"off"`), `full_reconcile_interval_secs` (0 = klockslaget gäller), `prune` (true), `max_delete_ratio` (0,2), `max_delete_floor` (10), `status_file` (`"watch-status.json"`, relativ till `state_dir`; tom = av).

## 5. Kodkonventioner

- `cargo fmt`, `cargo clippy --all-targets -- -D warnings` och `cargo test` ska vara gröna före varje commit (pre-commit-hooken och CI kör dem i container).
- Workspace-lints i `Cargo.toml`: `unsafe_code = "forbid"`, `clippy::unwrap_used` m.fl. Ingen `unsafe` utan motivering och beslut.
- **Inga nya crates utan motivering** i commit-meddelandet. Riktlinjer: `tokio`, `reqwest` (bara `rustls`), `clap`, `serde`/`serde_json`, `toml`, `sha2`, `quick-xml`, `image`, `unicode-normalization`, `getrandom`/`rand`, `tracing`, `resvg`. Inte `serde_yaml` (arkiverat), inga OpenSSL-beroenden.
- `Cargo.lock` checkas in; alla byggen körs med `--locked`. Tredjepartsavbilder låses med tagg + digest.
- **All kod och alla identifierare på engelska; dokumentation och kommentarer på svenska.** Fel- och loggmeddelanden på engelska.
- `anyhow` i binär-/kommandolagret, `thiserror` för typade fel i biblioteksmoduler, `tracing` för loggning (JSON-rader till stdout och `/state/logs/`).
- Nya beteenden har tester; krav-ID (t.ex. `FR-12`) står i testnamnet eller en kommentar. Docling och `svg-worker` mockas (t.ex. `wiremock`) med fixtures från `tests/fixtures/docling-responses/`.
- Testdata är syntetisk. Filnamn som bara skiljer i skiftläge eller NFC/NFD skapas i testerna inne i Linux-containern (de kan inte checkas ut på Windows).

## 6. Får aldrig göras

- Skriva till källträdet.
- Lägga något i `DST` som invarianterna i avsnitt 3 inte tillåter (loggar, manifest, temporärfiler, bilder utanför `_assets/`).
- Länka in ML-runtimes (Docling, ONNX Runtime, torch …) i `docmirror`.
- Patcha paket någon annanstans än i `svg-worker`-avbildens build (`docker/svg-worker.Dockerfile`), eller vid körning.
- Öppna utgående nätverk från `backend`-nätverket (det är `internal: true`).
- Checka in modellvikter, `.env` eller testdata med personuppgifter.
- Installera eller förutsätta en lokal Rust-/Python-verktygskedja.
- Ändra format för källrad, markörer, bildtextblock eller index utan att höja `schema`.

## 7. Öppna frågor / beslut

Beslut från `specifikation.md` ("Beslut"), 2026-12-10:

- **Behörigheter:** PoC:n körs på **en** icke-känslig källkatalog med enhetliga rättigheter, med separat speglat `DST` och central `_assets/`. `DST` ska ha samma åtkomst som `SRC` (skrivs även in i README). Ett sidecar-läge tas upp senare; `writer` och `index` hålls separerade från val av målplats men koden förbereds inte i övrigt.
- **Indexets innehåll:** `_index.jsonl` innehåller bara metadata, aldrig extraherad text, så att sökning över `DST` inte ger dubbla träffar.
- **Foton:** vektoriseras inte. De ligger kvar i det rasterformat Docling levererar (eller källfilens format för fristående bilder). Samma reserv när vektorisering misslyckas.
- **`--force` och tidsstämpel:** `converted_at` ligger kvar i frontmatter. `--force` skriver alltid om alla `.md`; SVG genereras om bara när `svg_params` ändrats eller med `--force-svg`.
- **Ingen lokal byggmiljö:** allt bygge, test och lint sker i flerstegsbyggen och containrar.

Beslut 2026-12-10 (efter Steg 0, se `docs/steg0-*.md`):

- **Separata vLLM-versioner:** `granite-vlm` kör `vllm/vllm-openai:v0.35.0` (första release med Granite Docling; v0.33.0 saknar stödet), `svg-worker` kör `v0.33.0` som Unlimited-SVG låser. Två avbilder på cirka 10 GB vardera.
- **Täthetsroutern (500M):** routern kan inte köras på klientsidan (`docmirror` är `FROM scratch` utan ML, och varken docling-rs-serve eller docling-serve kör den mot extern vLLM). Därför skickas `fine_route=true` för **alla** sidor som standard, via `DOCLING_RS_VLM_EXTRA_BODY='{"mm_processor_kwargs":{"fine_route":true}}'` i compose och `--trust-request-mm-kwargs` på `granite-vlm`. Konfigurerbart (`vlm.fine_route`, `GRANITE_FINE_ROUTE`; från WP6 sätts extra body av `docling`s startskript). 2B saknar fin väg och får ingen extra body.
- **Bilder från docling-rs:** kommer bara som PNG-data-URI:er (`images=embedded`; `referenced` stöds inte). `docmirror` avkodar dem. PNG räknas som "det format Docling levererar"; JPEG i DOCX omkodas av Docling till PNG, vilket accepteras (originalet hämtas inte ur DOCX-zippen).
- **OCR:** standard `ocr_engine = "tesseract"`, `ocr_lang = "swe"`, eftersom den inbyggda PP-OCR bara stöder `en`/`ch` och tappar svenska diakritiska tecken på isolerade tecken. Sätts både i `config.toml` och som serverstandard (`DOCLING_RS_OCR_ENGINE`/`_LANG`) i compose.
- **GPU-minne:** `--gpu-memory-utilization` 0,30 (`granite-vlm`) och 0,55 (`svg-worker`) är **preliminära** och ska verifieras på GPU-maskin (Steg 0 punkt 2).
- **Ingen NVIDIA-GPU på utvecklingsmaskinen** (Intel Arc): `granite-vlm` och `svg-worker` definieras fullt ut men verifieras lokalt bara mot mockar. GPU-tester är `#[ignore]`. Steg 0 punkt 1, 2, 5 och 6 (GPU-delarna) är öppna till första körningen på GPU-maskin.
- **DOCX ger ingen sidproveniens** (`prov: []`, `pages: {}`), i linje med specen: DOCX får inga sidmarkörer.

Implementationsval i WP1:

- **En `docmirror`-tjänst per profil** (`docmirror`, `docmirror-cpu`, `docmirror-py`, samma avbild) så att `--no-vlm`/`--no-svg` blir implicita i `cpu` via miljövariabler. Compose kan inte variera miljö per profil för en och samma tjänst.
- **`docling-py`** nås under nätverksaliaset `docling`, så samma `docling.url` fungerar för båda backends. Profilerna `gpu`/`cpu` och `docling-py` ska inte kombineras.
- **`SRC_PATH`/`DST_PATH`** har ett medvetet ogiltigt standardvärde i compose i stället för `${VAR:?}`, eftersom compose annars fallerar även för `dev`-profilen.
- **`svg.retry_temperature = 0.3`**: det enda omförsöket görs med högre temperatur, eftersom temperatur 0 ger samma svar igen.
- **`--force-svg` tillsammans med avstängd SVG** ger fel vid körning (inte i `clap`), eftersom `DOCMIRROR_NO_SVG=false` annars räknas som angiven.
- **Licenser i runtime-avbilden:** `LICENSE` och en genererad lista över tredjepartscrates med licens (`/licenses/THIRD-PARTY-CRATES.txt`, från `cargo tree`). Fullständiga licenstexter (t.ex. `cargo-about`) tas upp i WP9. (Löst i WP9: `/licenses/THIRD-PARTY-LICENSES.txt`.)


Implementationsval i WP3 (2026-12-10):

- **Nya crates:** `unicode-normalization` (NFC), `getrandom` 0.4 (CSPRNG för id:n och temporärfilnamn; samma version som `tempfile` drar in), `sha2` 0.11 (`md_sha256` vid avstämning, senare källfiler och bilder), `serde_json` (JSONL). `tempfile` bara som dev-beroende. Ingen `url`/`percent-encoding`: kodningen är ett tjugotal rader och reglerna nedan är egna.
- **Ny modul `fsio`:** atomisk skrivning (`.docmirror-tmp-<16 hex>` i målkatalogen, `fsync`, `rename`, `fsync` av katalogen), städning av temporärfiler, SHA-256. Används av `index` nu och `writer` i WP4.
- **Sorteringsordning i `_index.jsonl`:** `meta`, `doc`, `asset` (som i specens exempel), inte alfabetisk typordning; inom typ på `key`. Fältet `type` står först på varje rad (serde internt taggad).
- **Id-kodning:** 128 bitar kodas från mest signifikanta biten med två nollbitar utfyllnad **sist**, så att första tecknet (shard) är jämnt fördelat över 32 tecken. Genererade id:n slutar därför på `0 4 8 c g m r w`; tolkningen godtar alla alfabetstecken.
- **Kollisioner:** jämförelsenyckel = NFC och, med `case_insensitive_target`, Unicode `to_lowercase`. Den första i bytevis sorterad ordning behåller namnet; suffix delas ut i ett andra pass så att ett suffixnamn aldrig tar en senare fils oförändrade namn. Även fil mot katalog räknas (källfilen `a` mot katalogen `a.md/`). Kolliderande dokument får fältet `collides_with` (källsökvägen som behöll namnet) i `doc`-posten. Reserverade namn i `SRC`-roten jämförs på samma sätt (`_Assets` avbryter när `case_insensitive_target = true`).
- **Länkkodning:** relativa asset-länkar procentkodar mellanslag, `()<>[]%#?\"'` och styrtecken men lämnar å/ä/ö som UTF-8 (läsbart, renderare klarar det). `source_url` kodar all icke-ASCII som UTF-8-byte (`%C3%B6`) och används exakt som på disk (ingen NFC); redan kodade `%XX` i basen lämnas.
- **Journal:** `fsync` per `append`/`append_batch` (en batch per dokument rekommenderas). Operationer valideras mot minnesbilden innan de journalförs. Återuppspelning är idempotent ("senaste vinner"), eftersom ett avbrott mellan snapshot och trunkering spelar upp journalen ovanpå en snapshot som redan har ändringarna. En otolkbar sista rad ignoreras med varning och tas bort när journalen öppnas; en otolkbar rad mitt i är ett fel.
- **Avstämning** är uppdelad i `plan` (läser) och `apply` (tar bort temporärfiler, asset-filer utan post och tomma shard-kataloger). Dokument med saknad/ändrad `.md` eller saknat asset, `.md` utan post, assets utan referenser och främmande filer rapporteras till anroparen (WP4) och tas inte bort här.

Implementationsval i WP4 (2026-12-10):

- **Nya crates:** `tokio` (bara `rt`, `rt-multi-thread`; WP5 lägger till det reqwest behöver), `globset` (utan standardfunktioner) för `exclude`/temp-mönster, `yaml-rust2` **bara som dev-beroende** (tolkar frontmatter i testerna; frontmatter skrivs för hand). `tracing-subscriber` fick funktionen `registry` (två lager: stdout + körlogg). Ingen `async-trait`: traits returnerar `BoxFuture` (`Pin<Box<dyn Future + Send>>`), implementationer skriver `Box::pin(async move { … })`. Ingen `image` ännu: dimensioner för PNG/JPEG/GIF/WebP/TIFF/BMP läses ur filhuvudet med egen kod; `image` behövs först för klassificeringen i WP7.
- **Mellanmodell (`model`)** enligt WP4-beskrivningen, med två avvikelser: bildblocket är `Block::Image(ImageBlock)` (egen struct, så att bilder kan itereras och skickas vidare), och `ProcessedImage` har `asset: Option<AssetRecord>` och `link_target_path: Option<String>` (överhoppade/misslyckade bilder har ingen asset). `model::Route` har `Unsupported`; i index och frontmatter blir den `route: null`.
- **Dedup under samtidig körning:** `AssetLookup::remember` returnerar det gällande assetet för en bild-SHA; förlorar en uppgift kapplöpningen tar den bort sin egen fil och länkar till vinnarens. Ett återanvänt asset vars fil saknas skrivs om på samma sökväg.
- **Inkrementellt:** storlek + mtime (sekundupplösning, RFC 3339) är snabb väg. Vid avvikelse jämförs SHA-256; är innehållet oförändrat uppdateras bara `source_mtime`/`source_size` i `doc`-posten (frontmatter i `.md` behåller den gamla mtime), så att nästa körning tar snabba vägen. Dokument med status `failed` försöks alltid igen; `unsupported` gör det inte.
- **Platshållaren i `cli::default_services`:** native och VLM var `UnsupportedConverter` med orsaken `docling-klient saknas (WP5)`. Löst i WP5 med en allmän omkonverteringsregel (se nedan), inte med strängjämförelse.
- **Omroutning (ändrad i WP6: bara textlagret räknas):** en PDF med färre än 50 icke-blanka tecken per sida på native-vägen går om till VLM när VLM är påslagen; misslyckas VLM behålls native-resultatet med status `partial`. Utan VLM gäller native med OCR (Tesseract `swe`).
- **Borttagning:** undantagna källor (`exclude`, markörfil) tas alltid bort: `doc`-post först (journal), sedan `.md` och tomma speglade kataloger, och assets som bara de använde. `--prune` tar bort försvunna källor och alla assets utan referenser. Asset-poster vars fil saknas och som inte refereras tas alltid bort. En `.md` utan post tas bort med `--prune` eller om den hör till en undantagen sökväg; annars skrivs den över om den är ett planerat mål.
- **Källraden** har länkmålet inom `<…>` (`[namn](<url>)`), så att reserven `source_path` med mellanslag också blir en giltig länk; `<`/`>` i den kodas. Länktexten escapar bara `\ [ ]` så att filnamnet förblir sökbart. Saknade antal utelämnas; `1 sida`/`1 bild` i singular.
- **Bilder som inte lagras** skrivs som `<!-- docmirror:image-skipped <orsak> -->` eller `<!-- docmirror:image-failed <orsak> -->`, följt av bildtext och OCR-text som vanliga rader (utan `image-text`-block, som kräver ett id). Ett misslyckat bildsteg ger dokumentstatus `partial`.
- **Frontmatter** innehåller även `title` (om konverteraren gav en) och `collides_with` (vid kollision). `versions` får alltid `docmirror`.
- **Slutkod:** 0 utan fel, 2 om någon fil fick `failed`, 1 vid fel som avbryter körningen (reserverat namn, `DST` i `SRC`, `state_dir` i `DST`, I/O-fel i `DST`/journal). Sammanfattningen skrivs som en JSON-rad (`{"summary":…}`) eller som text beroende på `--log-format`, och loggas i körloggen.
- **Torrkörning** läser index och journal utan att öppna journalen för skrivning; varken `DST` eller `state_dir` skapas eller ändras, och körloggen skrivs inte.
- **`.dockerignore`** undantar `!tests/fixtures/**/*.md`, eftersom korpusen har en `.md`-källfil som testerna i `--target test` behöver.

Implementationsval i WP5 (2026-12-10):

- **Nya crates:** `reqwest` 0.13 (`default-features = false`, `rustls-no-provider` + `multipart`) och `rustls` 0.23 med bara `ring`: ingen OpenSSL och ingen `aws-lc-rs` (stort C-bibliotek), så det statiska musl-bygget `FROM scratch` fungerar (runtime-avbilden är 9,7 MB). `ring::default_provider` är markerad som föråldrad (saknar post-kvant-nyckelutbyte); det accepteras eftersom tjänsterna nås med `http://` på det interna nätverket. `tiff` 0.11 (bara `fax`, `lzw`, `deflate`; ingen JPEG-i-TIFF) och `png` 0.18, båda rena Rust, för uppdelning av flersidig TIFF; `image` behövs inte. `wiremock` och `tokio`-funktionen `macros` bara som dev-beroenden (mock av Docling). `tokio` fick `time` (backoff) och `sync` (semafor). Ingen `base64`-crate: data-URI:er avkodas med egen kod (cirka 30 rader).
- **TLS i `FROM scratch`:** avbilden saknar CA-certifikat. Då byggs klienten med en tom rotlista (rustls-platform-verifier vägrar annars att starta), så `https://` kräver att certifikat monteras och `SSL_CERT_FILE` sätts. `http://` påverkas inte.
- **Omförsök:** anslutningsfel och HTTP 429/502/503/504 försöks om (högst `http.max_retries`, exponentiell backoff `backoff_initial_ms`…`backoff_max_ms`, `Retry-After` i sekunder respekteras upp till taket). **Avvikelse från "5xx":** HTTP 500 försöks inte om, eftersom docling-rs svarar 500 när själva konverteringen misslyckas (OpenAPI: "Conversion failed") och samma fil ger samma fel. En tidsgräns (`docling.timeout_secs`) försöks inte heller om. Semaforen (`docling.max_concurrency`) hålls per försök, inte under backoff.
- **Felkartläggning:** `rs` 415/422 → `unsupported` med Doclings orsak; 400/413/500 → `failed` (försöks igen nästa körning). `py`: 415 och `status: skipped` → `unsupported`, 422 (FastAPI-validering) och `status: failure` → `failed`. `X-Docling-Status: partial_success`/`status: partial_success` → `partial` med `X-Docling-Errors` som orsak. Ett batchsvar `{"results":[…]}` (arkiv) → `unsupported`; arkiv routas ändå till `unsupported` innan Docling anropas.
- **Hälsokontroll:** `Converter::preflight` körs efter crawl och beslut men innan något skrivs, bara om någon fil ska till en riktig konverterare (en körning utan ändringar kräver inte Docling). `rs`: `GET /ready` (503 under uppvärmning försöks om), `py`: `GET /health`. Fel avbryter körningen med kod 1 och ett meddelande om att starta `docling`.
- **Omkonverteringsregel (ersätter WP4:s platshållare):** ett dokument med status `unsupported` **och utan `backend`** i `doc`-posten (ingen riktig konverterare har försökt) konverteras om när routern nu väljer en väg vars konverterare är tillgänglig (`Converter::available()`, `false` för `UnsupportedConverter`). Dokument som Docling avvisat (t.ex. 422) får `backend` satt och konverteras bara om vid ändrad källa eller `--force`, så att de inte försöks varje körning.
- **Filnamn till Docling:** `input.<ändelse>` (ASCII; `jpeg` → `jpg`). Docling väljer format på ändelsen; originalnamnet finns redan i `docmirror`.
- **Mappningen (`clients::docling::mapper`):** `title` → H1, `section_header` nivå *n* → H*n*+1 (som Doclings egen Markdown), `list`/`ordered_list` → en lista per grupp (nästlade plattas ut), `inline` → ett stycke, `code` → kod, övriga textetiketter (inkl. `footnote`, `formula`) → stycke. `caption` som en bild/tabell pekar på blir bildtext (bild) eller stycke före tabellen och upprepas inte. Innehållslagret `furniture` hoppas alltid över (HTML-titeln står annars två gånger); `page_header`/`page_footer` hoppas över med `docling.skip_page_furniture = true` (ny nyckel, standard). Bildtext = `meta.description.text`, annars texten i bildens barn. Tabellens första rad är rubrikrad om någon cell har `column_header`.
- **Lägen:** `prov[0].page_no` → `page=` (PDF, TIFF) eller `slide=` (PPTX), XLSX → `sheet=` från grupper med etiketten `sheet`; DOCX/HTML/MD/CSV får inga markörer även om Docling skulle ge proveniens. Antal: `pages` för PDF/TIFF, `slides` för PPTX, `sheets` för XLSX; fristående enkelbilder får inget antal.
- **Fristående bilder:** ett enda bildblock med källfilens egna byte och all OCR-text (`texts[]`, bildbeskrivningar, tabellrader) som bildtext; inga stycken. Kan Docling inte läsa bilden (t.ex. 422 för ett format) blir dokumentet `partial` med bilden kvar; anslutningsfel ger `failed`. **Flersidig TIFF** delas upp i `docmirror` (`images::multipage`): varje sida skickas som PNG, och `.md` får `page=N` + ett bildblock per sida med sidans PNG som asset (spec: "varje sida blir en egen asset"). En TIFF med en sida, eller en som inte går att avkoda (t.ex. JPEG-i-TIFF, palett), skickas hel och behåller sitt format.
- **VLM:** samma klient med `pipeline=vlm` (`rs`) respektive `pipeline=vlm` och serverns standardpreset (`py`). Med `--no-vlm` är VLM-vägen en `UnsupportedConverter` (routern väljer den då aldrig). Tröskeln för omroutning är konfigurerbar: `vlm.min_chars_per_page = 50` (ny nyckel).
- **Normalisering (`text`):** ordning: mjuka bindestreck, nollbreddstecken (U+200B–U+200D, U+2060, U+FEFF), ligaturer (`ﬀ ﬁ ﬂ ﬃ ﬄ ﬅ ﬆ`), NFC; för stycken, rubriker och listpunkter därefter ihopslagning av blanktecken till ett mellanslag (hårda mellanslag U+00A0/U+202F/U+2007 lämnas, de skiljer siffergrupper som `2 500`) och avstavning. **Avstavningsregeln:** `<bokstav><gemen>-` + exakt ett blanktecken/en radbrytning + ord som börjar med gemen slås ihop (`doku- ment` → `dokument`), **utom** när nästa ord är `och`, `eller`, `samt`, `respektive`, `resp`, `till`, `som`, `men`, `utan`, `plus` (och engelska `and`, `or`, `to`): svenska hängande bindestreck (`för- och nackdelar`). Ingen ihopslagning före versal/siffra eller efter enbokstavsord (`e- post`). Tabellceller blir en rad (`join_table_cell_lines`; avstängd skrivs `<br>`). Bildtext behåller sina rader.
- **Compose:** `docling` har även profilen `dev` så att `itest` kan bero på den. `itest` ligger på `backend` (för `docling`) och `default` (crates.io); `backend` förblir internt.
- **Resultat mot korpusen (CPU, native, Tesseract `swe`, ingen VLM/SVG):** alla 25 frågor i `questions.jsonl` hittas med rätt läge (text 12/12, table 5/5, image-text 4/4, ocr 4/4), även `q23` (TIFF sida 2) tack vare uppdelningen. Andra körningen konverterar 0 filer.

Implementationsval i WP6 (2026-12-10):

- **Modellval:** `--model 500m|2b` / `vlm.model` / `DOCMIRROR_VLM_MODEL`. I compose följer allt `GRANITE_MODEL=500m|2b` (ersätter de tidigare `GRANITE_MODEL=<repo>`, `GRANITE_REVISION`, `GRANITE_EXTRA_BODY`). `granite-vlm` startas av ett `sh -c`-skript som väljer repo, låst revision och flaggor: 500m får `--gpu-memory-utilization` (`GRANITE_GPU_MEMORY_UTILIZATION`, standard 0,30) och `--trust-request-mm-kwargs`; 2b får ingen av dem (som modellkortet), utom `--gpu-memory-utilization` när variabeln är satt. `--served-model-name` = repo-id:t. `docling` startas också via skript: `DOCLING_RS_VLM_MODEL` = repo-id:t, och `DOCLING_RS_VLM_EXTRA_BODY` (fine_route) bara för 500m med `GRANITE_FINE_ROUTE=true`. Skriptet för `granite-vlm` är provkört med en låtsas-`vllm` för 500m/2b/ogiltigt värde, inte på GPU.
- **`vlm_model` per anrop:** `docmirror` skickar `vlm_model=<repo-id>` med `pipeline=vlm` (backend `rs`). **Verifierat** mot docling-rs-serve 2.100.1: fungerar utan `--allow-url-fetch` (bara `vlm_endpoint` kräver det) och har företräde framför `DOCLING_RS_VLM_MODEL`. `py` skickar det inte (serverns preset väljer modell).
- **Modellkontroll (fail fast):** med VLM påslagen gör VLM-konverterarens `preflight` `GET {vlm.url}/models` (`clients::openai`, med omförsök enligt `[http]`), före första skrivningen. Saknas repo-id:t för `--model` avbryts körningen med kod 1 och ett meddelande som säger vilken modell som serveras och att `--model` och `GRANITE_MODEL` ska stämma. Precis som kontrollen av Docling körs den bara när någon fil ska konverteras. `versions` får `vlm_model` och `vlm_model_revision` (den låsta revisionen ur `VlmModel`; vLLM:s `/v1/models` visar ingen revision) för dokument som gick VLM-vägen.
- **Routing (ersätter WP4-regeln):** en PDF räknas som skannad när **textlagret** har färre än `vlm.min_chars_per_page` icke-blanka tecken per sida. Text på sidor som Docling OCR:ade (`confidence.pages[n].ocr_score` satt, det vill säga sidan saknade textlager) räknas inte. Skälet: native-vägen gör alltid OCR med Tesseract, så den gamla regeln skickade aldrig en skannad PDF till VLM. Med VLM påslagen går `skannat-avtal.pdf` till VLM; med `--no-vlm` behålls native-resultatet med OCR.
- **Fristående bilder går alltid native med OCR** (avvikelse från specens "bilder som innehåller text via VLM"): Tesseract `swe` är verifierad på svenska, Granite Docling V2 saknar svenska i modellkortet, och bildflödet behöver ändå bildens egna byte. Kan prövas igen efter utvärderingen på GPU.
- **VLM-fel:** bara ett VLM-resultat med status `ok`/`partial` ersätter native-resultatet. När alla sidor misslyckas i VLM-anropet (t.ex. 404 "model does not exist" från vLLM) svarar docling-rs **422** (`parse error: vlm: … (all N pages failed)`), vilket annars hade blivit `unsupported`. Både det och fel/`failed` ger native-resultatet med status `partial` och orsaken `VLM-vägen misslyckades: …`.
- **`mock-openai`** (ny crate i workspacen, lib + bin): handskriven HTTP/1.1 på tokio (`net`, `io-util`) och `serde_json`, **inga nya externa crates** (hyper/axum behövs inte för en mock: Content-Length/chunked in, `Connection: close` ut, SSE för `stream: true`). Den svarar som vLLM med `GET /v1/models`, `POST /v1/chat/completions` (404 vid fel `model`), `/health` och `/healthz`. Granite-läget ger DocLang med `VLM-MOCK` och svensk text; svg-läget ger `ok`/`broken`/`huge`/`first-broken-then-ok` (trasig första gången per bild, alltså per hash av bild-URL:en). Hälsokontrollen är underkommandot `mock-openai healthcheck` (`FROM scratch`). Mocken är dev-beroende i `docmirror`, så att testerna kan köra den in-process.
- **Profilen `mock`:** `docling` (samma tjänst, även profilen `mock`), `mock-granite`/`mock-svg` med nätverksalias `granite-vlm`/`svg-worker` (inga ändrade URL:er i konfigurationen), `docmirror-mock` (VLM och SVG påslagna) och `itest-mock`. SVG-vägen används inte förrän i WP7; `mock-svg` startas redan nu.
- **Testhjälp:** frågekontrollen ligger i `crates/docmirror/tests/common/mod.rs` och används av `docling_live_corpus_questions` och det nya `questions_from_env` (e2e mot ett befintligt `DST`; WP8 formaliserar den).
- **Resultat:** profilen `mock` på korpusen: bara `avtal/skannat-avtal.pdf` gick VLM (`route: vlm`, `VLM-MOCK`-text, `vlm_model`/`vlm_model_revision` i frontmatter); invarianterna håller; frågorna 23/25, där de enda missarna är q06/q07 (den skannade PDF:ens text har ersatts av mocken). Andra körningen konverterar 0 filer. Profilen `cpu` är oförändrad med 25/25 och 0 vid andra körningen. Docling skickade `prompt <doclang>`, `skip_special_tokens:false`, `temperature 0`, `max_tokens 8192` och `mm_processor_kwargs {"fine_route":true}` till mocken.

Implementationsval i WP7 (2026-12-10):

- **Nya crates:** `image` 0.25 (`default-features = false`, bara `png`, `jpeg` (zune-jpeg), `gif`, `bmp`, `webp`, `tiff`; ingen rayon), som står på riktlinjelistan: avkodning med EXIF-orientering (`ImageDecoder::orientation`), första GIF-rutan och Catmull-Rom-skalning (samma kubiska kärna som PIL:s BICUBIC). Alla kodekar är ren Rust (drar med sig `moxcms`/`pxfm`, också ren Rust), `tiff` 0.11 delas med WP5, och musl-bygget `FROM scratch` påverkas inte. Egen skalning och JPEG-avkodning hade varit mer kod utan vinst. `quick-xml` 0.42 (riktlinjelistan) för SVG-validering. Ingen regex- eller base64-crate: extraktionen och base64-kodningen är egen kod (cirka 20 rader vardera). Dev-profilen kompilerar `image`, `zune-jpeg`, `png` och deflate-cratarna med `opt-level = 3` (testerna skalar till 2048×2048).
- **Klassificering (`images::classify`):** Doclings klass (`model::Classification` med konfidens, ny i mellanmodellen) används när den finns och `use_docling_classifier` är på: `photo_classes = ["photograph"]` → foto; `heuristic_classes = ["other", "full_page_image", "page_thumbnail"]` (ny nyckel) och konfidens under `min_confidence` → heuristiken; alla övriga 22 klasser (diagram, ritningar, kartor, tabeller, skärmbilder, logotyper, ikoner, signaturer, streckkoder …) → diagram. Heuristiken räknar på högst cirka 512×512 punkter (var *n*:te pixel, utan omsampling) **unika RGB-färger** och **plan andel** (höger- och undergranne skiljer högst 2 per kanal): diagram om färgerna är högst `diagram_max_unique_colors` (1024) eller plan andel är minst `diagram_min_flat_ratio` (0,8, ersätter den oanvända `diagram_min_edge_ratio`). Kalibrering: organisationsschemat 16 färger/0,92, PPTX- och DOCX-diagrammen 16 färger/0,93, TIFF-sidorna 2 färger; `fjällbild.jpg` 23 523 färger/0,04 och `probe-inputs/photo.jpg` 44 836/0,57 → foto. Bilder som inte går att avkoda (t.ex. JPEG-i-TIFF) blir foto, alltså orört raster. Fristående JPEG:er avkodas också (inget "JPEG är alltid foto"), så att ett JPEG-diagram kan vektoriseras; `fjällbild.jpg` blir foto. Klassen räknas även med `--no-svg` (`kind` i indexet). De skannade TIFF-sidorna klassas som diagram och vektoriseras (två färger); det prövas i utvärderingen.
- **Förbehandling (`images::preprocess`)** som `infer_vllm.py`: EXIF-orientering, alfa mot vitt, `ImageOps.pad` till 2048×2048 med grått 127 (geometrin exakt som PIL inklusive Pythons avrundning till jämnt; även uppskalning), PNG, base64-data-URL. `PREPROCESS_VERSION` ingår i `svg_params`. Avkodning, klassificering och förbehandling körs i `spawn_blocking`.
- **Anropet (`clients::svg`):** `POST {svg.url}/chat/completions`, innehåll `[image_url, text "<image> SVG:"]`, `temperature`, `top_p` 1, `max_tokens`, `top_k` 0 och `repetition_penalty` 1 på toppnivå. **Avvikelse:** `stream: false` (referensklienten strömmar bara för förloppsvisning). Samtidighet `svg.max_concurrency` (1). Med SVG påslagen kontrollerar `ImageProcessor::preflight` (ny metod, standard ingen kontroll) att `svg.model` serveras, före första skrivningen; fel avbryter med kod 1 som VLM-kontrollen.
- **Validering (`svg_validate`):** första `<svg` med ordgräns till första `</svg>` därefter (= `(?s)<svg\b.*?</svg>`), storlek ≤ `max_svg_bytes`, välformad XML med `quick-xml` (sluttaggar, dubbla attribut, bara fördefinierade entiteter och teckenreferenser som i ElementTree), exakt en rot med lokalt namn `svg`. Underkänt svar → **ett** omförsök med `retry_temperature` (0,3) → originalrastret med `status: vector_failed` och dokumentet `partial` ("N bild(er) kunde inte vektoriseras; originalrastret används"). 4xx från tjänsten räknas som underkänt svar; anslutningsfel, tidsgräns och 5xx ger reserven direkt.
- **`<metadata>`:** direkt efter rotens starttagg, innehållet är en JSON-rad `{"asset":"<id>","tool":"docmirror","version":"<v>"}` (sökbar med `rg <id>`), aldrig källan. `invariants::check` kontrollerar nu att varje `.svg`-asset har sitt id i metadata och är giltig.
- **`svg_params`** = 16 första hextecken av SHA-256 över `model`, `model_repo` (ny nyckel, `baidu/Unlimited-SVG`; indexets `model` blir `<repo>@<revision>`), `model_revision`, `temperature`, `retry_temperature`, `max_tokens`, `max_svg_bytes`, prompten och förbehandlingsversionen. URL, tidsgräns och samtidighet ingår inte.
- **Dedup och `--force-svg`:** `(image_sha256, svg_params)` mot index och det som skapats under körningen (`RunAssets` har nu separata tabeller för raster och vektor, `is_new` och `find_vector_by_image`). Ett `vector_failed`-raster vars post har samma `svg_params` (sätts bara när modellsvaret var ogiltigt, inte vid transportfel) försöks **inte** igen; transportfel försöks igen nästa gång dokumentet konverteras. `--force-svg` hoppar över dedup mot indexet (men inte mot det som genererats i samma körning) och **innebär omkonvertering av alla dokument** (som `--force`), eftersom SVG:er bara skapas när dokumentet konverteras. Id:t för ett befintligt vektorasset för samma bild behålls (`--force-svg`, ändrade `svg_params`, saknad fil), filen skrivs om på samma sökväg. Lås per bild-SHA i processorn, så att samma diagram i två dokument bara skickas en gång. Foton och `--no-svg` går direkt till `RasterProcessor` (med `kind` satt).
- **Writer:** alt-text = bildtexten, annars `Bild N` (N = bildens ordningsnummer bland bildblocken i dokumentet, överhoppade inräknade), aldrig filnamnet. Bildtextblocket: en rad per OCR-rad, tomma rader bort, lösa `|` i radens början och slut tas bort (`| Styrgrupp` → `Styrgrupp`); `|` inne i raden lämnas. Formatet för blocket är oförändrat (ingen schemahöjning).
- **`svg-worker`-avbilden:** steget `patch` kör `docker/svg-worker/patch_deepseek_ocr.py` (README:ns kod; sökvägen via `find_spec`, jämförd med README:ns `sysconfig`-sökväg; varje regex måste träffa exakt en rad) och `verify_patch.py` (källtext, AST och import av modulen; fungerar utan GPU). Steget `runtime` är basavbilden plus bara den patchade filen (kontrolleras igen, bytekoden kompileras om), `serve.sh` som `ENTRYPOINT` (`vllm serve baidu/Unlimited-SVG --revision b6398465… --served-model-name Unlimited-SVG` med README:ns flaggor, `--host 0.0.0.0 --port 8000`, `--gpu-memory-utilization ${SVG_GPU_MEMORY_UTILIZATION:-0.55}`, extra argument sist) och miljön `VLLM_USE_V2_MODEL_RUNNER=0`, `TRITON_ALLOW_NON_CONSTEXPR_GLOBALS=1`, `HF_HOME=/models`, `HF_HUB_OFFLINE=1`, `LD_LIBRARY_PATH=/usr/local/lib/python3.12/dist-packages/nvidia/cudnn/lib:<basens värde>`. **Verifierat vid build:** basavbilden innehåller redan exakt `nvidia-cudnn-cu13 9.24.0.43` (och `torch 2.14.0+cu130`, `transformers 5.20.2`), så inget installeras; bygget avbryts om katalogen, `libcudnn.so.9` eller versionen avviker. Originalvärdena före patchen var `BASE_SIZE = 1024`, `IMAGE_SIZE = 640`, `CROP_MODE = True` (rad 21–23), som i Steg 0. Compose: `svg-worker` har ingen `command` längre, `SVG_GPU_MEMORY_UTILIZATION` från `.env`, samma hälsokontroll (`/health`).
- **`mock-openai`:** loggraden har även `top_p`, `top_k`, `repetition_penalty` och bild-URL:ens prefix; `serve_recorded` samlar anropen in-process (tester av anropets form). `itest-mock` beror på `mock-svg` och kör `vlm_mock_live` och nya `svg_mock_live` (`MOCK_SVG` väljer förväntningar). Ny fixture `tests/fixtures/images/pptx-org-chart.png` (PPTX-bilden i `projektoversikt.json` är ersatt med 1×1).
- **Resultat (korpusen, runtime-avbilden):** profilen `mock` med `MOCK_SVG=ok`: 6 assets, 5 `diagram/vector/ok` (organisationsschemat, PPTX-schemat, DOCX-tidplanen, två TIFF-sidor) och 1 `photo/raster/ok` (`fjällbild.jpg`), 5 SVG-anrop; andra körningen 0 konverteringar och 0 anrop; `--force` skriver om alla 14 `.md` med 0 nya anrop (6 återanvända assets); `--force-svg` 5 nya anrop med samma id:n. Frågor 23/25 (bara q06/q07, mock-VLM), invarianterna håller. Med `MOCK_SVG=broken`: 5 `diagram/raster/vector_failed` (två anrop per bild, 0 och 0,3), dokumenten `partial`, frågor 23/25, andra körningen 0. Profilen `cpu`: 5 `diagram/raster/ok` + 1 `photo/raster/ok`, frågor 25/25, andra körningen 0.

Implementationsval i WP8 (2026-12-10):

- **Ny crate:** `resvg` 0.51 (riktlinjelistan), `default-features = false` med bara `text` och `system-fonts`: ren Rust (tiny-skia, usvg, fontdb, harfrust, skrifa), delar `png` 0.18 med övriga, inga rasterbilder i SVG och ingen svgz. Musl-bygget `FROM scratch` påverkas inte (runtime-avbilden 16,2 MB mot tidigare 11,3 MB, statisk enligt `file`). Avbilden har inga typsnitt, så `<text>` syns inte i de renderade PNG:erna där; rapporten säger det (`fontdb` hittar 0 typsnitt). Inga andra nya crates.
- **CLI:** `evaluate SRC DST [--questions F] [--report-dir D] [--models 500m,2b] [--backends rs,py] [--no-convert] [--force] [--force-svg] [--prune] [--note T]… [--fail-under R]` plus samma överstyrningar som `convert`. `SRC`/`DST` är positionella (som `convert`). `--questions` utan värde: `/config/questions.jsonl` om den finns (monteras med `-v`, frågorna ligger inte i runtime-avbilden), annars hoppas testet över. `--report-dir` standard `<state_dir>/reports`; får inte ligga i `DST` eller `SRC` (kontrolleras innan något skapas).
- **Kombinationer:** backend × modell. En kombination använder `DST` och `state_dir` som de är; flera får `<DST>/<backend>-<modell>/` och journal i `<state_dir>/evaluate/<backend>-<modell>/`, och varje underkatalog är ett eget `DST` (invarianterna gäller per underkatalog, `<DST>` självt innehåller bara underkatalogerna). Compose-profilerna serverar en backend och en modell åt gången, så i praktiken jämförs 500M/2B och `rs`/`py` med en körning per profil/`GRANITE_MODEL` och samma `--report-dir` (andra rapporten samma dag får `eval-<datum>-<HHMMSS>.md`).
- **Tider:** `pipeline::Summary::documents` (ny, `#[serde(skip)]`, syns inte i sammanfattningsraden) har en `DocResult` per konverterat dokument med `elapsed_secs` mätt i uppgiften (konvertering, bildflöde, skrivning). Aldrig i index eller `.md`. Per filtyp redovisas filer/s, sidor/s och bilder/s per arbetare (summa av dokumenttider); totalt väggtid. Oförändrade filer konverteras inte och saknar tid; rapporten säger det (`--force` eller tomt `DST` ger fullständiga tider).
- **Originalraster för sida vid sida:** `evaluate::Recorder` kapslar in bildflödet (`ImageProcessor`) och sparar byten för varje bild som blev ett vektorasset; inga ändringar i pipelinen eller `DST`. Originalet skrivs oförändrat (PNG/JPEG/GIF/WebP) eller omkodat till PNG (TIFF/BMP), SVG:n renderas med `resvg` till originalets storlek (bredd × höjd ur asset-posten, proportionerna behålls). Med `--no-convert` finns inget original (anmärkning i rapporten).
- **Sök- och spårbarhetstestet** (`evaluate::questions`) ersätter testhjälpen i `tests/common` (som nu är ett skal): sökorden matchas **skiftlägesokänsligt** (NFC, `to_lowercase`) och bokstavligt, alla på samma rad, i **alla** `.md` i `DST` (utom `_assets/`, frontmatter söks inte); träffen löses upp med `source_path`/`source_url` ur frontmatter och närmaste `docmirror:loc` ovanför. Utfall: träff (någon träff med rätt källa och läge), `sökord saknas` (även "inte på samma rad"), `fel källa`, `fel läge`. Citering: `<source_url eller source_path> (sida N | bild N | blad "X" | del "X")`.
- **Bildtext som `<text>`:** unika normaliserade ord (gemener, delat på icke-alfanumeriskt, minst två tecken) i bildtextblocket för assetet jämförs med texten i SVG:ns `<text>`/`<tspan>` (quick-xml, entiteter upplösta). Redovisas per asset och totalt.
- **Statistik** kommer ur `DST` (index + `.md`), inte ur körningens sammanfattning, så att `--no-convert` ger samma tabeller: status per dokument, per bildklass assets/SVG ok/`vector_failed`/raster utan försök, andel lyckade = ok/(ok+`vector_failed`), median/max SVG-storlek, återanvändning = 1 − unika/referenser (plus nya/återanvända i körningen). Iakttagelser: tabeller, markörer, bildtextblock, antal å/ä/ö, misstänkt kodning (`Ã¥`-mönster, U+FFFD, kombinerande tecken) per dokument, och om sökord med å/ä/ö står ordagrant i förväntad källa; rubriker för manuella iakttagelser (tabeller, formler, svensk text, flerkolumnslayout).
- **Slutkod:** 0 även när frågor missar eller filer blir `failed` (rapporten är resultatet), 1 vid fatalt fel eller om en kombinations `convert` avbröts (rapporten skrivs ändå), **3** när den lägsta träffandelen är under `--fail-under` (eller när `--fail-under` anges utan frågor). Sammanfattning på stdout som `{"evaluate":{"report":…,"hit_rate":…}}`.
- **`reports/`** i repot innehåller incheckade exempelrapporter (inte i `.gitignore`, men i `.dockerignore`).
- **Resultat:** korpusen med runtime-avbilden, rapporterna i `reports/`. Profilen `cpu` (`reports/eval-2026-12-10-cpu.md`, `rs`, Tesseract `swe`, ingen VLM/SVG): 14 dokument, 12 `ok` och 2 `unsupported` (ZIP, DWG), frågor 25/25 (text 12/12, table 5/5, image-text 4/4, ocr 4/4), invarianterna håller, 18 av 18 sökord med å/ä/ö ordagrant, ingen misstänkt kodning; 15,4 s väggtid (0,9 filer/s; TIFF 10,6 s, PNG 6,7 s och PDF 5,3 s per fil är långsammast); 5 diagram och 1 foto som raster utan SVG-försök. Profilen `mock` med `MOCK_SVG=ok` (`reports/eval-2026-12-10-mock.md` + `eval-2026-12-10-mock/`, 144 kB): 12 `ok`, 2 `unsupported`, frågor 23/25 (bara q06/q07, mock-VLM:en ersätter den skannade PDF:ens text), 5/5 diagram till SVG (100 %), median och max 438 B (mockens fasta SVG), 0 av 51 bildtextord som `<text>` (mockens SVG har bara `VLM-MOCK-SVG`), invarianterna håller. Mockens siffror är inga kvalitetsmått; de riktiga SVG- och VLM-måtten kräver en GPU-maskin. Bildkatalogen döptes om till `eval-2026-12-10-mock/` vid kopieringen till repot (länkarna justerade).

Implementationsval i WP9 (2026-12-10/11):

- **`scripts/release-check.sh`** (POSIX sh; Git Bash och Linux; kräver bara docker, compose och git): steg a–h enligt skripthuvudet, stannar vid första fel, sammanfattning till `<tmp>/release-check-summary.md` (sökvägen skrivs ut), loggar per steg i `<tmp>/logs/`. Allt körs i ett eget compose-projekt `docmirror-rc-<pid>` med ett genererat överlägg (`<tmp>/compose.release.yaml`): `docmirror-cpu`/`docmirror-mock` använder `docmirror:release` och mockarna `docmirror-mock-openai:release` från steg c (användarens `:local`-taggar rörs inte), `/state` och `/reports` är bind-monteringar i temp, och `cargo-registry`/`cargo-target` är de befintliga volymerna `docmirror_cargo-*` (`external`), så att `itest` inte kompilerar från noll. `trap` kör `down -v --remove-orphans` och tar bort arbetskatalogen; kvar blir sammanfattning, loggar och rapporter. På Linux körs `docmirror` som anroparens uid:gid (annars går utdata i temp inte att ta bort utan root); i Git Bash sätts `MSYS_NO_PATHCONV=1` och värdsökvägar går genom `cygpath -m`. `--update-reports` kopierar de genererade rapporterna till `reports/`.
- **Runtime-avbilden utan skal** kontrolleras på tre sätt: `--entrypoint /bin/sh` ska misslyckas, `docker export` får inte innehålla `bin/`, `sbin/`, `lib/`, `usr/` eller `sh`/`bash`/`ash`/`busybox`, och `/docmirror`, `/config/config.toml` och de tre licensfilerna ska finnas. `--version` ska vara exakt `docmirror <workspace.package.version>`.
- **GPU-detektering (`--gpu`):** Docker Desktop på Windows registrerar runtime `nvidia` även utan GPU, så `docker info` räcker inte; provet är `docker run --gpus all docmirror:release --version` (fallerar med "WSL environment detected but no adapters were found" här). Utan GPU rapporteras steget `skipped (no GPU)`. Med GPU krävs volymen `docmirror_models` (från `fetch-models`). Nytt ignorerat test `gpu_live_svg` (riktig `svg-worker` på organisationsschemat, VLM av).
- **`docmirror check DST`** (nytt underkommando): `invariants::check` i runtime-avbilden, JSON-rad `{"check":{"dst","ok","violations"}}` (eller text), slutkod 1 vid brott eller om `DST` inte går att läsa. Behövs eftersom avbilden saknar skal och testerna kräver verktygskedjan. Ersätter inte `check_dst_from_env` (frågekontrollen finns kvar som test).
- **`evaluate --report-label LABEL`:** rapporten heter `eval-<datum>-<etikett>.md` med bildkatalogen `eval-<datum>-<etikett>/` (krock: `-<HHMMSS>` som tidigare). Etiketten är 1–40 tecken ur `A-Za-z0-9._-` utan inledande punkt. Därmed är rapporterna i `reports/` oredigerad utdata från release-kontrollen; den handredigerade mockrapporten (omdöpt bildkatalog) är borttagen. Datumet i containern var 2026-12-10, så filerna heter `eval-2026-12-10-cpu.md` och `eval-2026-12-10-mock.md`.
- **Licenstexter:** steget `about-tool` installerar `cargo-about` 0.9.3 (`--locked --features cli`; utan `cli` byggs ingen binär), steget `licenses` kör `cargo about generate --locked --fail` för `crates/docmirror` med `about.toml` och `about.hbs` i roten (inte i `docker/`, som är undantagen i `.dockerignore`). Bara mål `x86_64-unknown-linux-musl`, utan dev- och byggberoenden, egna crates (`publish = false`) utelämnas. Tillåtna licenser: MIT, Apache-2.0, Unicode-3.0, BSD-3-Clause, BSD-2-Clause, ISC, Zlib, 0BSD, Unlicense, Apache-2.0 WITH LLVM-exception, BSL-1.0; `workarounds = ["ring", "rustls"]`. Nyckeln `no-clearly-defined` finns inte i 0.9 (konfigurationen avvisas). Resultatet `/licenses/THIRD-PARTY-LICENSES.txt` (cirka 215 kB) ligger bredvid `THIRD-PARTY-CRATES.txt`. En ny licens bryter bygget med flit.
- **Release-agenten** (`.claude/agents/release.md`): släpper bara när release-kontrollen är grön, version ur `[workspace.package]`, tagg `v<version>` får inte finnas, `CHANGELOG.md`-post genereras ur `git log` per arbetspaket om den saknas (egen commit som måste gå igenom pre-commit-hooken), annoterad tagg, `gh release create --verify-tag` med ändringar, testresultat, kända begränsningar och länkar till rapporterna; HTTPS-remoten med gh:s credential helper, aldrig force-push, omskrivning eller `--no-verify`.
- **`README.md` och `CHANGELOG.md`** (svenska, Keep a Changelog). Versionen är fortfarande 0.1.0 (första release), daterad 2026-12-11.
- **Resultat:** `scripts/release-check.sh --allow-dirty --update-reports` grön på utvecklingsmaskinen (Windows, Docker Desktop, ingen NVIDIA-GPU): git 0 s, compose 4 s, bygge och avbildskontroller 192 s, itest + itest-mock 122 s, e2e `cpu` 34 s (25/25, andra körningen 0, `--force` 14, invarianter), e2e `mock` 64 s (`ok`: 5 SVG, 23/25; `broken`: 5 `vector_failed`, 4 dokument `partial`, invarianter), svg-worker och GPU hoppade över. En andra körning med `--gpu` gav samma resultat (bygge 208 s, itest 89 s, e2e 32 s och 64 s) och steget h `skipped (no GPU)`. Inga fel i koden hittades av kontrollen; i skriptet rättades GPU-provet (se ovan) och att `--update-reports` lämnade gamla bilder kvar vid samma rapportnamn.

Öppna frågor:

- transformers-version i `vllm/vllm-openai:v0.35.0` (kräver ≥ 5.23.0 för Granite Docling V2); kontrolleras på GPU-maskin.
- WP6, bara på GPU (`scripts/release-check.sh --gpu`): `gpu_live_granite`, att `granite-vlm` startar med skriptet (500m och 2b, offline med låst revision), `--gpu-memory-utilization` för 500m och 2b tillsammans med `svg-worker`, att vLLM v0.35.0 godtar `mm_processor_kwargs.fine_route` från docling, VLM-tider per sida och svensk kvalitet på `skannat-avtal.pdf`.
- Svensk kvalitet i Granite Docling V2 (svenska saknas i modellkortets språklista).
- Om `ocr_lang = "swe+eng"` fungerar i docling-rs (bara `swe` är verifierat).
- `py`-backenden är testad mot mock och compat-fixturen, inte mot en körande `docling-serve` (profilen `docling-py`); särskilt `ocr_lang` (Tesseract-kod `swe` mot BCP-47 `sv`) och VLM-preset behöver verifieras.
- WP7, bara på GPU: `gpu_live_svg`, att `svg-worker` startar (patchad processor, cuDNN 9.24 via `LD_LIBRARY_PATH`, `--compilation-config`, offline med låst revision) och svarar med giltig SVG på korpusens diagram vid temperatur 0 och 0,3 (Steg 0 punkt 5); `SVG_GPU_MEMORY_UTILIZATION` 0,55 tillsammans med `granite-vlm`; tid per SVG och hur ofta `max_tokens` 30000 eller `max_svg_bytes` 1 MiB slår i; om `top_k: 0` godtas av vLLM 0.33.0 (referensklienten skickar det).
- WP8, bara på GPU: `evaluate` i profilen `gpu` med riktiga modeller (andel bildtext som `<text>` i Unlimited-SVG:s utdata, SVG-storlekar, VLM-tider per sida, 500M mot 2B), och manuella iakttagelser i rapporten. `resvg` renderar inte text i `FROM scratch` (inga typsnitt); vill man se texten i PNG:erna kan rapporten köras med `--no-convert` i en avbild med typsnitt.
- Klassificeringens tröskelvärden (`diagram_max_unique_colors`, `diagram_min_flat_ratio`) är kalibrerade på fyra syntetiska bilder; utvärderingen (WP8) ska pröva dem på verkliga foton, JPEG-diagram och skannade sidor.

## Granskningsfixar (2026-12-11)

Regressionstester heter `review_NN_*` (NN = fyndets nummer).

1. **Skrivfel för en `.md`** (ENAMETOOLONG, ENOTDIR, en katalog i vägen) är ett fel för just den filen. `.md` skrivs nu i huvudloopen (`pipeline::commit`) i ordningen assets → `.md` → `doc`-post. Misslyckas skrivningen skrivs ingen post. En befintlig post får `needs_retry`, filen listas som `failed` (slutkod 2) och försöks igen nästa körning. `reconcile` räknar en `.md` som är en katalog som saknad.
2. **`\` och styrtecken i källnamn** blir U+FF3C respektive U+FFFD i målsökvägen (`paths::target_base`). `source_path`/`source_url` är exakta. En post som inte kan journalföras (`Index::check_doc`) är ett fel för den filen. Bara journal- och indexfel (`IndexError::is_fatal`) avbryter körningen.
3. **`check_layout`** jämför kanoniska sökvägar: närmaste befintliga förfader kanoniseras och resten läggs till lexikalt. Avvisas: `DST` = `SRC`, `DST` i `SRC`, `SRC` i `DST`, `state_dir` i `SRC` eller i (eller =) `DST`, och `SRC` i `state_dir`.
4. **Journalen hör till ett `DST`.** `_meta.dst_id` skapas vid första öppningen och skrivs som journalhuvud. En främmande journal avvisas, eller kastas med `--discard-journal`. En journal utan huvud (äldre version) godtas. Använd en state-volym per `DST`.
5. **`needs_retry`** sätts i `doc`-posten (serde-standard `false`, utelämnas då) vid transportfel: svg-worker eller granite-vlm nås inte, tidsgräns, eller 502–504 efter omförsöken. Det gäller `ConvertError::Unavailable` och `ProcessedImage::needs_retry`. Dokumentet blir `partial` och konverteras om varje körning tills det lyckas. Ett ogiltigt modellsvar blir `vector_failed` med `svg_params` och försöks inte igen med samma parametrar.
6. **Borttagning av gamla `.md` och `.md` utan post** skonar en fil som bara skiljer sig i skiftläge eller Unicode-form från en planerad `.md` (`paths::fold_key`), om den är samma fil (dev+inode; går det inte att avgöra tas den inte bort).
7. **`exclude`, temp-mönster och markörfilen** jämförs i NFC och, med `exclude_case_insensitive = true` (standard), skiftlägesokänsligt.
8. **Oläsbara kataloger och poster** (`CrawlResult::unreadable`) skyddar sin utdata från `--prune` och från hanteringen av försvunna källor i körningen. De listas som varning i sammanfattningen.
9. **SIGTERM/SIGINT** (tokio-featuren `signal`, som drar in `signal-hook-registry`, MIT/Apache-2.0): inga nya filer schemaläggs och pågående får `shutdown_grace_secs` (60) på sig. Sedan skrivs kontrollpunkt och körningen avslutas med slutkod 130. Vid fatalt fel skrivs kontrollpunkt om det går. Compose har `init: true` och `stop_grace_period: 90s`. Testbart via `pipeline::run_until`.
10. **Misslyckad vektorisering** av en bild som redan har ett raster (t.ex. från `--no-svg`) uppdaterar rasterposten till `vector_failed` med aktuella `svg_params` (`AssetLookup::replace`).
11. **`source_mtime` lagras med nanosekunder** (`format_mtime`). Äldre poster i sekunder faller tillbaka på SHA-256: bara posten uppdateras, `.md` skrivs inte om. Filer med mtime mindre än 2 s före crawlningen (eller i framtiden) kontrolleras alltid med hash.
12. **Text i HTML-kommentarer** delas upp tills inget `--` finns kvar.
13. **Markörlik text i innehållet** (`<!-- docmirror:`, `<!-- /docmirror:`) skrivs som `&lt;!-- …` (`writer::neutralize_markers`). Det gäller stycken, rubriker, listor, tabellceller, kod, bildtexter och bildtextblock.
14. **Storleksgränser:**
    - `max_file_size` (512 MiB): större källfiler blir `unsupported` med orsaken "filen är större än max_file_size". Höjs gränsen konverteras de.
    - `docling.max_response_bytes` (256 MiB).
    - svg-worker-svar: högst 8 MiB + `svg.max_svg_bytes`, annars ogiltigt modellsvar.
    - Svar läses i bitar med gräns (`http::read_body_limited`). Begäranskroppar delas som `bytes::Bytes` mellan omförsöken, och TIFF-uppdelning körs i `spawn_blocking`.
    - Ny direkt beroende: `bytes` (fanns redan i trädet via reqwest/hyper).
15. **Reserverade namn i `SRC`-roten** kontrolleras efter `exclude` och markörfilen. Felmeddelandet föreslår att man byter namn eller lägger till namnet i `exclude`.

## Beslut WP10 (2026-12-11)

Modellerna på CPU, fjärrmotorer och sidmarkörer på VLM-vägen (#11). Underlag: `docs/steg0-cpu-runners.md`.

1. **Modellservrar på CPU är egna avbilder** (`docker/granite-cpu.Dockerfile`, `docker/svg-cpu.Dockerfile`, bygg-kontext `docker/`). Flerstegsbygge på `python:3.12-slim@sha256:5b5fe805…` (deps → test → runtime), låsta hjul (`docker/cpu-server/requirements-*.txt`, torch från PyTorch:s CPU-index), venv i `/opt/venv`, `USER 65532:65532`, `HF_HOME=/models`, `HF_HUB_OFFLINE=1`, skrivskyddat rotfilsystem med tmpfs `/tmp`, vikterna från volymen `models` (skrivskyddad). Gemensam server i standardbiblioteket (`openai_compat.py`): `/health`, `/v1/models`, `/v1/chat/completions` (icke-strömmande), ett anrop i taget, `MODEL_IDLE_UNLOAD_SECS` (0 = aldrig) släpper modellen efter tomgång, `malloc_trim` efter laddning och avlastning, valfri `API_KEY` (Bearer). Ingen paketpatch.
   - `granite-cpu`: transformers 5.23.0, torch 2.14.0+cpu, `GRANITE_MODEL=500m|2b` (låsta revisioner), serverat modellnamn = repo-id, bf16. Tolkar docling-rs fält (`mm_processor_kwargs.fine_route`, `stop`, `max_tokens`, `temperature`).
   - `svg-cpu`: transformers 4.46.3, torch 2.6.0+cpu, `Unlimited-SVG` med `custom_code`; `.cuda()` görs till identitet i processen (inte i filerna), `infer`-parametrarna som i `svg-worker` (2048/2048, `crop_mode=False`). `MAX_TOKENS_CAP` (30000).
   - pytest körs i steget `--target test` (`docker build -f docker/granite-cpu.Dockerfile --target test docker`, 24 + 24 tester). GPU-tjänsten `svg-worker` är oförändrad.
   - `fetch-models` kör `chmod -R a+rX /models` efter nedladdningen (HF-filer kan ha läge 600, och CPU-tjänsterna kör som 65532).
2. **Compose-profiler:** `cpu-vlm` (`docling` + `granite-cpu` med alias `granite-vlm` + `docmirror-cpu-vlm`, SVG av), `cpu-svg` (`svg-cpu` med alias `svg-worker` + `docmirror-cpu-svg`, VLM av; `svg.timeout_secs` = `CPU_SVG_TIMEOUT_SECS`, standard 7200), `cpu-vlm-vllm` (`granite-cpu-vllm`: `vllm/vllm-openai-cpu:v0.35.0-x86_64@sha256:5af55dea…`, `--model-impl transformers --enforce-eager`, `VLLM_CPU_KVCACHE_SPACE=2`; 7–8 GiB RAM, så på 16 GB inte tillsammans med `cpu-svg`) och `remote` (`docmirror-remote` + `docling-remote` på nätverken `backend` och `remote`; `backend` förblir internt). `mem_limit` per modelltjänst (`GRANITE_CPU_MEM_LIMIT` 3g, `GRANITE_VLLM_MEM_LIMIT` 10g, `SVG_CPU_MEM_LIMIT` 14g). Giltiga kombinationer står i huvudet i `compose.yaml`: en av `gpu`, `cpu`, `cpu-vlm`, `cpu-vlm-vllm`, `mock`, `docling-py`, `remote`; `cpu-svg` ensam eller med `cpu-vlm`/`cpu-vlm-vllm` (då `-e DOCMIRROR_NO_SVG=false`); `dev` med vilken som helst. Alla tio profiler och de två kombinationerna klarar `config -q` (release-kontrollens steg b).
3. **Fjärrmotorer:** `vlm.api_key`/`svg.api_key` (typen `Secret`: `Debug` och `Serialize` skriver `***`, tom sträng avvisas) sätts bara ur miljön `DOCMIRROR_VLM_API_KEY`/`DOCMIRROR_SVG_API_KEY` och skickas som Bearer till `/v1/models` och chattanropen. Docling får nyckeln via `DOCLING_RS_VLM_API_KEY` (tom tas bort i startskriptet). Nya överstyrningar `--vlm-url`, `--svg-url`, `--svg-timeout-secs` (`DOCMIRROR_VLM_URL`, `DOCMIRROR_SVG_URL`, `DOCMIRROR_SVG_TIMEOUT_SECS`). TLS: rustls med Mozillas rötter inbyggda (ny crate `webpki-roots`, CDLA-Permissive-2.0, tillagd i `about.toml`: reqwest 0.13 har ingen webpki-feature och avbilden `FROM scratch` saknar systemets rotcertifikat), plus `SSL_CERT_FILE` och `http.extra_ca_file` (PEM; fel fil = konfigurationsfel). Testcrates `rcgen` och `tokio-rustls` (bara dev) för https-testerna i `tests/remote.rs`. Rekommenderade tidsgränser på CPU: `docling.vlm_timeout` (`DOCLING_VLM_TIMEOUT`) 600 s för 500M, 1200 s för 2B; `svg.timeout_secs` 7200.
4. **Sidmarkörer på VLM-vägen (fel 6.1 i `docs/steg0-cpu-runners.md`):** docling-rs VLM-väg ger tom `prov`, så dokumentet fick bara en markör. Docling-klienten konverterar nu en PDF sida för sida (`pages=N-N`, parallellt inom samtidighetsgränsen) när sidantalet från native-vägen är större än 1, tar bort modellens egna `<location>`-markörer och sätter `page=N`. En enkel sida får `page=1`. Saknar svaret markörer trots flera sidor görs samma uppdelning. Misslyckas en sida blir dokumentet `partial` ("VLM-vägen gav inte alla sidor: sida N …"), transportfel ger `Unavailable` (`needs_retry`). `mock-openai` svarar med `<location value="N"/>` i sitt DocLang. Regressionstest `wp10_vlm_page_markers`.
5. **Uppmätt på utvecklingsmaskinen** (Docker Desktop, 8 vCPU, 15 GiB, ingen GPU): `granite-cpu` 500M laddar på 7,7 s och tar 0,75 GiB. En lätt sida tar 13–17 s (1819 prompt-token, 75–101 utdata-token), en tät sida 134 s, och `skannat-avtal.pdf` (2 sidor) 33 s från början till slut, med rätt svensk text och `page=1`/`page=2`. `svg-cpu` laddar på 43–46 s med en topp på cirka 13 GiB (därav 14g). Efter laddningen tar den 2,3 GiB och under generering cirka 5 GiB. Organisationsschemat gav 640 token på 102 s (6,3 tok/s), giltig SVG. Utan `malloc_trim` efter laddningen låg RSS kvar på 11 GiB och processen dödades av OOM vid första anropet. Utvärderingen: `reports/eval-2026-12-11-cpu-vlm.md`.
6. **Release-kontrollen:** steg i (`--cpu-models`, standard av) bygger `granite-cpu` (test och runtime), kör `evaluate` i `cpu-vlm` och kräver att alla frågor utanför VLM-dokumentet träffar, att `skannat-avtal.pdf` gick VLM-vägen med `page=1` och `page=2` och att invarianterna håller.

Kommandon:

```sh
docker build -f docker/granite-cpu.Dockerfile --target test docker   # pytest
docker build -f docker/svg-cpu.Dockerfile --target test docker
docker compose --profile cpu-vlm run --rm docmirror-cpu-vlm convert /src /dst
docker compose --profile cpu-svg run --rm docmirror-cpu-svg convert /src /dst
docker compose --profile cpu-vlm --profile cpu-svg run --rm -e DOCMIRROR_NO_SVG=false docmirror-cpu-vlm convert /src /dst
REMOTE_VLM_URL=https://vlm.example/v1 REMOTE_VLM_API_KEY=… docker compose --profile remote run --rm docmirror-remote convert /src /dst
# riktig Granite på CPU mot testet (ignorerat):
docker compose --profile cpu-vlm up -d --wait docling granite-cpu
docker compose --profile dev run --rm --no-deps -e DOCLING_URL=http://docling:5001 \
  -e VLM_URL=http://granite-vlm:8000/v1 itest cargo test --locked --test vlm_live -- --ignored cpu_live_granite --nocapture
scripts/release-check.sh --allow-dirty --cpu-models
```

Öppna frågor WP10: Granite 2B på CPU är inte körd genom docling (bara direkt i Steg 0). `granite-cpu-vllm` är startad i Steg 0 men inte körd genom docmirror. SVG-kvaliteten på CPU är bara prövad på organisationsschemat. Profilen `remote` är testad mot TLS-mockar, inte mot en riktig fjärrtjänst.

## Beslut WP11 (2026-12-11)

Bevakning i stället för nattlig timer (#12, steg 11.1 och 11.3). Underlag: `docs/utredning-bevakning.md`.

1. **Mål:** Linux-värdar och Docker Desktop. Polling fungerar överallt. inotify används bara där monteringen stöder det: `watch::mountinfo` läser filsystemstypen för `/src` ur `/proc/self/mountinfo`. ext2–4, xfs, btrfs, tmpfs, overlay och zfs ger ja. 9p, drvfs, virtiofs, cifs/smb3, nfs och fuse ger nej, och då pollas det bara. `events = auto|on|off` (`--events`, `DOCMIRROR_WATCH_EVENTS`): `auto` följer monteringen, `on` försöker alltid och `off` stänger av.
2. **Crate `inotify` 0.11 (ISC, `default-features = false`, bara Linux)** i stället för `notify` (CC0-1.0 finns inte i `about.toml`:s lista och drar in mer än vi behöver). Händelserna läses icke-blockerande i en egen tråd. Bevakningen är rekursiv, nya kataloger läggs till och samma filter som crawlern gäller (`Filters::skips_dir`/`ignores_change`). Vid `IN_Q_OVERFLOW` körs en inkrementell pass direkt. Når vi `max_user_watches` eller fd-gränsen (ENOSPC/EMFILE/ENOMEM) loggas en varning och det blir bara polling. Debounce är `event_debounce_ms` (2000) och skjuts upp högst 5 × debounce.
3. **`watch` ersätter den nattliga timern** och gör själv en fullständig avstämning med SHA-256 (`RunOptions::verify_hashes`), varje dag vid `full_reconcile_at` lokal tid eller var `full_reconcile_interval_secs`. Tidszonen kommer ur `TZ`. Det kan vara en POSIX-sträng (det enda som fungerar i `FROM scratch`, compose sätter `WATCH_TZ` som standard till `CET-1CEST,M3.5.0,M10.5.0/3`), en zoneinfo-fil eller `/etc/localtime`. Annars används UTC med en varning. Vid omställning till sommartid gäller normaltid, och vid dubbeltimmen den första.
4. **Schemaläggaren** (`watch::scheduler`) är en ren tillståndsmaskin: polltimer, händelser, uppskjutna filer och full avstämning. Utlösare som kommer under en pass slås ihop till en pass. Filer som är yngre än `settle_secs` skjuts upp (`RunOptions::min_age`, `Summary::deferred`) och räknas inte som försvunna. Ny pass sker när den yngsta är gammal nog.
5. **Spärr mot massborttagning** (`pipeline::DeleteGuard`, bara i `watch`): borttagningar av försvunna källor hoppas över när de är fler än `max(max_delete_floor, max_delete_ratio × antal doc-poster)`, eller när källan är tom men indexet inte är det, till exempel en montering som försvann. Undantagna filer tas fortfarande bort. Orsaken står i `Summary::delete_guard` och i statusfilen. `convert --prune` är oförändrat.
6. **Drift:** en statusrad per pass (`watch pass finished`), daglig logg `<state>/logs/watch-<UTC-datum>.jsonl`, statusfil `watch-status.json` (atomisk, hjärtslag var 30:e s) och `healthcheck --watch`. SIGTERM när `watch` väntar ger slutkod 0. Avbryts en pass skrivs kontrollpunkt och slutkoden blir 130. Tillfälliga fel (källan saknas, crawl, Docling nås inte) räknas i `consecutive_errors` och `watch` fortsätter. Fatala fel stoppar med kod 1. Compose: `restart: unless-stopped`, `init: true`, `stop_grace_period: 90s`.
7. **Uppmätt** (utvecklingsmaskinen): i processen inotify cirka 0,3 s (debounce 200 ms) mot polling cirka 1,0 s (poll 1 s). Levande test i `mock` (settle 2 s, debounce 2 s): inotify ny/ändrad/borttagen fil 2,1/2,1/2,1 s. Polling med 5 s: 2,3/3,9/5,0 s. Windows-bindmontering (9p) blir bara polling, som det ska.

Öppna frågor WP11: 11.2 (modellgrind, `docmirror-watch` i `gpu` beror fortfarande på friska modelltjänster) och 11.4 återstår. Kostnaden för polling över SMB/NFS på stora träd är inte uppmätt. inotify på overlay är bara provat i containern med namngiven volym.
