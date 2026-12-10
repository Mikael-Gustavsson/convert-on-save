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

Nätverk: `backend` är `internal: true` (ingen utgående trafik); `egress` används bara av `fetch-models`. Volymer: `models` (vikter, delas av GPU-tjänsterna, som körs med `HF_HUB_OFFLINE=1`), `state` (journal, loggar, rapporter, cache), samt bind-monteringar `/src:ro` och `/dst`.

**Varför `docmirror` bara pratar HTTP och är `FROM scratch`:** all ML (Docling, ONNX, vLLM) ligger i egna containrar bakom HTTP. `docmirror` länkar därför inte in någon ML-runtime eller C-bibliotek och kan byggas som en statisk binär utan skal, pakethanterare eller libc i avbilden. Det ger en liten avbild med minimal attackyta, utbytbara backends (`docling.backend = "rs" | "py"`) och mockbara gränssnitt i testerna. Konsekvens: hälsokontrollen är ett eget underkommando, `docmirror healthcheck`, eftersom avbilden saknar curl.

### Moduler (`crates/docmirror/src/`)

| Modul | Ansvar | WP |
|---|---|---|
| `cli` | `clap`-gränssnitt: `convert`, `evaluate`, `healthcheck` | 1 |
| `config` | Typad konfiguration (TOML + standardvärden + överstyrning från miljö/CLI), validering | 1 |
| `paths` | NFC, kollisioner (`~<6 tecken>`), reserverade namn, `SRC` som sökväg/`file://`, relativa länkar, `source_url` | 3 |
| `index` | `_index.jsonl`, journal, avstämning, ID-generering | 3 |
| `fsio` | Atomisk skrivning (temporärfil + `fsync` + `rename`), städning av temporärfiler, SHA-256 | 3 |
| `crawler` | Rekursiv crawl, dolda filer, temp-filer, `exclude`, `.docmirror-ignore` | 4 |
| `router` | native / VLM / unsupported, omroutning av skannat (`refine_route`) | 4, 6 |
| `model` | Mellanmodellen `ConvertedDocument` (block, lägen, bilder) som alla konverterare ger | 4 |
| `converters` | `Converter`-trait, `ConverterRegistry`, `UnsupportedConverter`, `MockConverter` | 4, 5, 6 |
| `text` | Textnormalisering (`normalize`); NFC i WP4, övriga regler WP5 | 4, 5 |
| `writer` | Atomisk skrivning, frontmatter, källrad, markörer, bildtextblock, relativa länkar | 4, 5 |
| `pipeline` | `convert`: index, avstämning, crawl, beslut, samtidig konvertering, borttagning, sammanfattning | 4 |
| `invariants` | `invariants::check(dst)`: kontroll av `DST`-invarianterna (tester, release-kontroll) | 4 |
| `logging` | `tracing` till stdout och körlogg `<state>/logs/run-<tid>.jsonl` | 4 |
| `clients::docling` | Adapter `rs`/`py` mot Docling | 5 |
| `clients::svg` | Klient mot `svg-worker` | 7 |
| `images` | `ImageProcessor`-söm, `RasterProcessor` (format, dimensioner, tröskel, dedup); klassificering och SVG i WP7 | 4, 7 |
| `svg_validate` | XML-validering, `<svg>`-rot, storleksgräns | 7 |
| `evaluate` | Rapport, `resvg`-rendering, sök- och spårbarhetstest | 8 |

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

# Utvärdering (rapport till /state/reports/)
docker compose --profile gpu run --rm docmirror evaluate
docker compose --profile cpu run --rm docmirror-cpu evaluate

# Validera compose-filen per profil
docker compose --profile gpu config -q
```

GPU-beroende integrationstester är `#[ignore]` och körs uttryckligen på en GPU-maskin, t.ex. `docker compose --profile dev run --rm test cargo test --locked -- --ignored` mot startade GPU-tjänster.

### Konfiguration

`config.toml` i projektroten är en dokumenterad exempelfil som exakt motsvarar standardvärdena (kontrolleras av ett enhetstest). Den monteras på `/config/config.toml`. Prioritet: standardvärden < fil < miljövariabler (`DOCMIRROR_CONFIG`, `DOCMIRROR_SOURCE_URL_BASE`, `DOCMIRROR_NO_SVG`, `DOCMIRROR_NO_VLM`, `DOCMIRROR_DOCLING_BACKEND`, `DOCMIRROR_LOG_FORMAT`, `DOCMIRROR_LOG_LEVEL`) och CLI-flaggor.

`docmirror healthcheck` läser konfigurationen (uttrycklig `--config` måste finnas; annars `/config/config.toml` om den finns, annars standardvärden), validerar den, skriver `ok` och avslutar med kod 0. Vid fel loggas orsaken och koden blir 1.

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
- **Täthetsroutern (500M):** routern kan inte köras på klientsidan (`docmirror` är `FROM scratch` utan ML, och varken docling-rs-serve eller docling-serve kör den mot extern vLLM). Därför skickas `fine_route=true` för **alla** sidor som standard, via `DOCLING_RS_VLM_EXTRA_BODY='{"mm_processor_kwargs":{"fine_route":true}}'` i compose och `--trust-request-mm-kwargs` på `granite-vlm`. Konfigurerbart (`vlm.fine_route`, `GRANITE_EXTRA_BODY`). 2B saknar fin väg och får tom extra body.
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
- **Licenser i runtime-avbilden:** `LICENSE` och en genererad lista över tredjepartscrates med licens (`/licenses/THIRD-PARTY-CRATES.txt`, från `cargo tree`). Fullständiga licenstexter (t.ex. `cargo-about`) tas upp i WP9.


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
- **Platshållaren i `cli::default_services`:** native och VLM är `UnsupportedConverter` med orsaken `docling-klient saknas (WP5)`. Sådana dokument räknas som oförändrade vid omkörning. **WP5 ska konvertera om dokument vars `status_reason` är platshållaren** (eller dokumentera att första körningen efter uppgraderingen kräver `--force`).
- **Omroutning:** en PDF med färre än 50 icke-blanka tecken per sida på native-vägen går om till VLM när VLM är påslagen; misslyckas VLM behålls native-resultatet med status `partial`. Utan VLM gäller native med OCR (Tesseract `swe`).
- **Borttagning:** undantagna källor (`exclude`, markörfil) tas alltid bort: `doc`-post först (journal), sedan `.md` och tomma speglade kataloger, och assets som bara de använde. `--prune` tar bort försvunna källor och alla assets utan referenser. Asset-poster vars fil saknas och som inte refereras tas alltid bort. En `.md` utan post tas bort med `--prune` eller om den hör till en undantagen sökväg; annars skrivs den över om den är ett planerat mål.
- **Källraden** har länkmålet inom `<…>` (`[namn](<url>)`), så att reserven `source_path` med mellanslag också blir en giltig länk; `<`/`>` i den kodas. Länktexten escapar bara `\ [ ]` så att filnamnet förblir sökbart. Saknade antal utelämnas; `1 sida`/`1 bild` i singular.
- **Bilder som inte lagras** skrivs som `<!-- docmirror:image-skipped <orsak> -->` eller `<!-- docmirror:image-failed <orsak> -->`, följt av bildtext och OCR-text som vanliga rader (utan `image-text`-block, som kräver ett id). Ett misslyckat bildsteg ger dokumentstatus `partial`.
- **Frontmatter** innehåller även `title` (om konverteraren gav en) och `collides_with` (vid kollision). `versions` får alltid `docmirror`.
- **Slutkod:** 0 utan fel, 2 om någon fil fick `failed`, 1 vid fel som avbryter körningen (reserverat namn, `DST` i `SRC`, `state_dir` i `DST`, I/O-fel i `DST`/journal). Sammanfattningen skrivs som en JSON-rad (`{"summary":…}`) eller som text beroende på `--log-format`, och loggas i körloggen.
- **Torrkörning** läser index och journal utan att öppna journalen för skrivning; varken `DST` eller `state_dir` skapas eller ändras, och körloggen skrivs inte.
- **`.dockerignore`** undantar `!tests/fixtures/**/*.md`, eftersom korpusen har en `.md`-källfil som testerna i `--target test` behöver.

Öppna frågor:

- transformers-version i `vllm/vllm-openai:v0.35.0` (kräver ≥ 5.23.0 för Granite Docling V2); kontrolleras på GPU-maskin.
- Svensk kvalitet i Granite Docling V2 (svenska saknas i modellkortets språklista).
- Om `ocr_lang = "swe+eng"` fungerar i docling-rs (bara `swe` är verifierat).
- Bildklassificering saknas för DOCX-bilder i docling-rs; heuristik i `docmirror` krävs (WP7).
