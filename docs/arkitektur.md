# Arkitektur

Översikt över docmirrors delsystem med en bild per delsystem. Bilderna visar komponenter,
hur de samverkar, vilka gränssnitt som exponeras och vilka modeller och externa
komponenter som används. Detaljer och beslut står i [AGENTS.md](../AGENTS.md) (med länkar vidare), [beslut/](beslut/README.md),
[specifikation.md](../specifikation.md) och de verifierade fakta i
[steg0-docling-rs.md](steg0-docling-rs.md) och [steg0-modeller.md](steg0-modeller.md).

Bilderna är handskrivna SVG-filer i [diagrams/](diagrams/). Färgerna betyder samma sak i
alla bilder: blått är egen kod eller egen avbild, grönt är tredjepartsavbilder som används
som de är, gult är volymer och data, lila streckat är värden och externa gränssnitt, och
en röd GPU-etikett betyder att tjänsten kräver NVIDIA-GPU.

- [Systemöversikt](#systemöversikt)
- [docmirror](#docmirror)
- [docling](#docling)
- [granite-vlm](#granite-vlm)
- [svg-worker](#svg-worker)
- [Modellerna på CPU och fjärrmotorer](#modellerna-på-cpu-och-fjärrmotorer)
- [Utdatakontraktet](#utdatakontraktet)
- [Bygge, test och release](#bygge-test-och-release)
- [Compose-profiler](#compose-profiler)

## Systemöversikt

![Systemöversikt: containrar, nätverk, volymer och externa gränssnitt](diagrams/oversikt.svg)

All körning sker i containrar via [`compose.yaml`](../compose.yaml). `docmirror` är den
enda egna komponenten i körflödet; den pratar bara HTTP och all ML ligger i egna containrar.

| Komponent | Roll | Avbild |
|---|---|---|
| `docmirror` | Orkestrerar: crawl, routing, HTTP-anrop, bildflöde, skrivning, index, journal | Egen, `FROM scratch` |
| `docling` | Dokumentkonvertering, OCR, bildklassificering, VLM-vägen | `docling-rs-serve:2.100.1` |
| `granite-vlm` | Granite Docling V2 för skannade sidor | `vllm/vllm-openai:v0.35.0` |
| `svg-worker` | Unlimited-SVG, ritar om diagram som SVG | Egen, på `vllm/vllm-openai:v0.33.0` |
| `fetch-models` | Engångsjobb som laddar ner vikterna | `vllm/vllm-openai:v0.35.0` |

**Externa gränssnitt:** källträdet monteras skrivskyddat på `/src`, målträdet på `/dst`,
journal och loggar i volymen `state` (`/state`), konfigurationen på `/config/config.toml`
(`:ro`). Ingen tjänst publicerar portar på värden; allt går över det interna nätverket
`backend`. Bara `fetch-models` når internet (nätverket `egress`), och bara för att hämta
låsta modellrevisioner från Hugging Face till volymen `models`. Konsumenten är en LLM eller
en människa som söker i `DST` med `rg`, `grep`, `find` och `cat`.

**Placering av modelltjänsterna.** `docling` och `docmirror` ser `granite-vlm` och
`svg-worker` bara som OpenAI-kompatibla endpoints (`DOCLING_RS_VLM_ENDPOINT`, `vlm.url`,
`svg.url`). Därför kan de köras lokalt på GPU (profilen `gpu`), lokalt på CPU, på en
fjärrvärd eller ersättas av mockar (profilen `mock`). `compose.yaml` definierar i dag bara
GPU-varianten och mockarna; en fjärrvärd kräver dessutom att nätverket släpper fram
trafiken, eftersom `backend` är internt.

Mer: [drift/profiler.md](drift/profiler.md),
[specifikation.md, Arkitektur](../specifikation.md#arkitektur).

## docmirror

![docmirror: moduler och dataflöde](diagrams/docmirror.svg)

En statiskt länkad Rust-binär (`x86_64-unknown-linux-musl`) i en tom avbild
(`FROM scratch`, cirka 16 MB, `USER 65532:65532`, `read_only`). All logik ligger i
biblioteket `crates/docmirror`; `main.rs` är ett tunt skal.

**Flödet** (`pipeline::convert`): indexet och journalen öppnas och stäms av mot `DST`,
`crawler` listar källfilerna, varje fil bedöms som oförändrad (storlek, mtime, SHA-256)
eller ska konverteras, `router` väljer `native`, `vlm` eller `unsupported`,
`converters` anropar Docling och ger mellanmodellen `ConvertedDocument`, `images`
hanterar bilderna, `writer` skriver `.md` atomiskt och `index` journalför posterna och
skriver `_index.jsonl` vid kontrollpunkter. `text` normaliserar texten.

**Gränssnitt:**

- CLI: `convert`, `evaluate`, `check`, `watch`, `healthcheck [--watch]` (slutkod 0, 1, 2
  eller 130).
- Filer: `/src` läses, `/dst` och `/state` skrivs, `/config/config.toml` läses.
- HTTP-klienter (`clients::http`: reqwest med rustls, tidsgräns, backoff, semafor per
  tjänst): `clients::docling` mot `docling:5001`, `clients::openai` mot
  `granite-vlm:8000/v1/models` (modellkontroll), `clients::svg` mot
  `svg-worker:8000/v1/chat/completions`.
- Loggar: JSON på stdout och `<state>/logs/run-<tid>.jsonl` (`watch`: en fil per dygn,
  `watch-<datum>.jsonl`).

**Bevakning** (`watch`, WP11): en långlivad loop runt samma pass
(`pipeline::run_until`). Modulen `watch` har en ren schemaläggare (`watch::scheduler`:
polltidur från förra passets slut, debounce för händelser, högst ett väntande pass,
uppskjutna filer, nattlig full avstämning), en inotify-källa i en egen tråd
(`watch::events`, bara signal, aldrig sanning), filsystemstypen ur
`/proc/self/mountinfo` (`watch::mountinfo`: inotify bara på lokala Linux-filsystem),
POSIX-tidszoner utan tidszonsdatabas (`watch::tz`) och statusfilen
`/state/watch-status.json` (`watch::status`, läses av `healthcheck --watch`). Pipelinen
fick tre valfria lägen för detta: `min_age` (settle: unga filer skjuts upp och behåller
sin utdata), `verify_hashes` (full avstämning) och `delete_guard` (spärr mot
massborttagning). Underlag och mätningar: [utredning-bevakning.md](utredning-bevakning.md).

Mer: [crates/docmirror/docs/moduler.md](../crates/docmirror/docs/moduler.md),
[utveckling/bygg-och-test.md](utveckling/bygg-och-test.md).

## docling

![docling: endpoints, pipelines och modeller](diagrams/docling.svg)

`docling` är tredjepartsavbilden `ghcr.io/docling-project/docling-rs-serve:2.100.1`
(låst digest), Rust-porten av Docling. Den körs på CPU som användare 10001 med
skrivskyddat rotfilsystem och svarar på port 5001 på nätverket `backend`.

**Endpoints:** `POST /v1/convert` (egen route, rå DoclingDocument-JSON, används av
docmirror), `POST /v1/convert/file` (kompatibel med Python-`docling-serve`),
`GET /ready` (503 tills uppvärmningen är klar; compose-hälsokontrollen) och `GET /health`.

**Anropet från docmirror** är multipart med `file`, `to=json`, `images=embedded`,
`do_picture_classification`, `do_picture_ocr`, `ocr_engine=tesseract`, `ocr_lang=swe`
och `document_timeout`; på VLM-vägen dessutom `pipeline=vlm` och `vlm_model`.

**Modeller i avbilden:** layoutmodell (RT-DETR, ONNX), TableFormer för tabeller,
Tesseract 5.5.3 med `swe` (den inbyggda PP-OCR klarar bara `en` och `ch`) och
DocumentFigureClassifier v2.5 (26 klasser) för bildklassificering. På VLM-vägen renderas
varje sida som PNG och skickas till `granite-vlm`; svaret (DocLang) blir DoclingDocument.

**Alternativ:** profilen `docling-py` kör Python-`docling-serve`
(`quay.io/docling-project/docling-serve-cpu:v1.41.0`) under samma nätverksnamn; docmirror
anropar då `POST /v1/convert/file` och kontrollerar `GET /health`.

Mer: [steg0-docling-rs.md](steg0-docling-rs.md),
[steg0-modeller.md avsnitt 3 och 4](steg0-modeller.md).

## granite-vlm

![granite-vlm: Granite Docling V2 i vLLM](diagrams/granite-vlm.svg)

`granite-vlm` kör Granite Docling V2 i `vllm/vllm-openai:v0.35.0` (första versionen med
stödet) bakom ett OpenAI-kompatibelt API på port 8000. `GRANITE_MODEL` väljer modell och
låst revision och ska vara samma för `granite-vlm`, `docling` och `docmirror`:

| `GRANITE_MODEL` | Modell och revision | Särskilt |
|---|---|---|
| `500m` (standard) | `ibm-granite/granite-docling-v2-500m@5c755096c2bda47ca448794fb842f758dd959a58` | `--gpu-memory-utilization 0.30`, `--trust-request-mm-kwargs`, fin väg (`fine_route`) för alla sidor |
| `2b` | `ibm-granite/granite-docling-v2-2b@1188de9c73d1944d15bbd03ea8691fffe9d1ac09` | ingen fin väg; vLLM:s standard för GPU-minne om inte `GRANITE_GPU_MEMORY_UTILIZATION` är satt |

**Endpoints:** `GET /v1/models` (docmirrors modellkontroll), `POST /v1/chat/completions`
(anropen från docling) och `GET /health` (hälsokontroll).

**Anropet:** docling skickar en sida i taget med prompten `<doclang>` (text först, sedan
sidbilden), `temperature: 0`, `skip_special_tokens: false` och stopp vid `</doclang>`.
`--served-model-name` är repo-id:t; namnet `granite-docling-v2` är det som får docling att
välja den prompten. Svaret är DocLang (XML med `<loc_N>`-koordinater och OTSL-tabeller),
som docling gör om till DoclingDocument och docmirror till Markdown med `page=`-markörer.

Vikterna läses ur volymen `models` med `HF_HUB_OFFLINE=1`. Svenska finns inte i
modellkortet, så fristående bilder går alltid native med Tesseract.

Mer: [steg0-modeller.md avsnitt 2](steg0-modeller.md),
[oppna-fragor.md](oppna-fragor.md).

## svg-worker

![svg-worker: bygge, tjänst och bildflödet i docmirror](diagrams/svg-worker.svg)

`svg-worker` är en egen, tunn avbild
([`docker/svg-worker.Dockerfile`](../docker/svg-worker.Dockerfile)) på
`vllm/vllm-openai:v0.33.0`, den version Unlimited-SVG låser. Vid build ändrar
[`patch_deepseek_ocr.py`](../docker/svg-worker/patch_deepseek_ocr.py) tre konstanter i
vLLM:s `deepseek_ocr.py` (`BASE_SIZE = 2048`, `IMAGE_SIZE = 2048`, `CROP_MODE = False`)
och [`verify_patch.py`](../docker/svg-worker/verify_patch.py) kontrollerar resultatet.
Patchen görs bara här, aldrig vid körning.

Tjänsten kör `vllm serve baidu/Unlimited-SVG` på låst revision
`b639846504cd82058351bd2db65da17c4a848b6c` som `Unlimited-SVG`, med `--max-num-seqs 1`
och flaggorna ur modellens README ([`serve.sh`](../docker/svg-worker/serve.sh)).
Endpoints: `GET /v1/models`, `POST /v1/chat/completions`, `GET /health` på port 8000.

**I docmirror** (`images::vector::SvgProcessor`): bilder under `min_side_px` hoppas över,
foton sparas som originalraster, och diagram dedupliceras på bildens SHA-256 och
`svg_params`. Bilden förbehandlas som i Unlimited-SVG:s klient (EXIF, alfa mot vitt,
utfylld till 2048 × 2048 med grått 127) och skickas med texten `<image> SVG:`,
`temperature: 0.0` och `max_tokens: 30000`. Svaret valideras (extraktion av `<svg>`,
XML, rotelement, storlek). Underkänns det görs ett omförsök med temperatur 0,3; underkänns
det igen sparas originalrastret med status `vector_failed` och dokumentet blir `partial`.

Mer: [steg0-modeller.md avsnitt 1](steg0-modeller.md),
[specifikation.md, Bilder](../specifikation.md#bilder-svg-eller-originalraster).


## Modellerna på CPU och fjärrmotorer

Utan GPU ersätts `granite-vlm` och `svg-worker` av egna CPU-tjänster med samma
nätverksnamn, så att `docling` och `docmirror` inte märker skillnad:

| Tjänst (profil) | Nås som | Avbild | Modell | Uppmätt (8 vCPU) |
|---|---|---|---|---|
| `granite-cpu` (`cpu-vlm`) | `granite-vlm` | Egen, [`docker/granite-cpu.Dockerfile`](../docker/granite-cpu.Dockerfile): `python:3.12-slim`, torch 2.14.0+cpu, transformers 5.23.0 | Granite Docling V2 500M/2B, bf16 | 13–17 s per lätt sida, 0,75 GiB |
| `granite-cpu-vllm` (`cpu-vlm-vllm`) | `granite-vlm` | `vllm/vllm-openai-cpu:v0.35.0-x86_64` (`--model-impl transformers --enforce-eager`) | samma | 7–8 GiB RAM |
| `svg-cpu` (`cpu-svg`) | `svg-worker` | Egen, [`docker/svg-cpu.Dockerfile`](../docker/svg-cpu.Dockerfile): torch 2.6.0+cpu, transformers 4.46.3 | Unlimited-SVG, bf16, 2048 × 2048 utan beskärning | 6–7 token/s, cirka 100 s för ett enkelt diagram; topp 13 GiB vid laddning |

De egna avbilderna delar en liten HTTP-server i standardbiblioteket
([`docker/cpu-server/openai_compat.py`](../docker/cpu-server/openai_compat.py)):
`GET /health`, `GET /v1/models`, `POST /v1/chat/completions`, ett anrop i taget, valfri
`API_KEY` (Bearer) och `MODEL_IDLE_UNLOAD_SECS` som släpper modellen efter tomgång. De kör
som 65532 med skrivskyddat rotfilsystem och läser vikterna skrivskyddat ur volymen `models`
(offline). pytest körs i byggsteget `test`. Unlimited-SVG:s modellkod anropar `.cuda()`;
servern gör anropet till identitet i processen, utan att ändra några paket.

**Sidmarkörer på VLM-vägen:** docling-rs VLM-väg ger ingen proveniens. docmirror skickar
därför en flersidig PDF en sida i taget (`pages=N-N`) och sätter `page=N` själv, oavsett
om modellen körs på GPU, CPU eller en fjärrmaskin.

**Fjärrmotorer (profilen `remote`):** `docmirror-remote` och `docling-remote` når en
annan maskin över nätverket `remote` (`REMOTE_VLM_URL`, `REMOTE_SVG_URL`). API-nycklarna
kommer bara ur miljön och skickas som Bearer. TLS använder rustls med Mozillas inbyggda
rötter, plus `SSL_CERT_FILE` eller `http.extra_ca_file` för en egen CA. `backend` förblir
internt.

Mer: [steg0-cpu-runners.md](steg0-cpu-runners.md),
[beslut/ (WP10)](beslut/README.md),
[profiler.md, Modellerna på CPU](drift/profiler.md#modellerna-på-cpu-uppmätta-tider).

## Utdatakontraktet

![Utdatakontraktet: DST-trädet, en .md, _index.jsonl och spårbarheten](diagrams/utdata.svg)

`DST` innehåller bara `.md`-filer i speglad struktur, bildfiler under
`_assets/<två första tecknen i id>/<id>.<ext>` och `_index.jsonl`. Varje `.md` har
frontmatter, en källrad, lägesmarkörer (`page=`, `slide=`, `sheet=`) och bildlänkar
följda av ett bildtextblock. `_index.jsonl` har en post per rad av typerna `meta`, `doc`
och `asset`; `doc.assets` pekar på `asset`-posternas nycklar och `asset.path` på filen.

En träff spåras så här: sök med `rg`, ta närmaste `docmirror:loc`-markör ovanför
träffraden som läge och `source_url` ur frontmatter som källa. Formatet är ett publikt
gränssnitt och ändras bara med höjt `schema`.

Mer: [kontrakt/utdata.md](kontrakt/utdata.md),
[specifikation.md, Spårbarhet](../specifikation.md#spårbarhet-till-originalet).

## Bygge, test och release

![Bygge, test och release](diagrams/bygg-och-test.svg)

[`docker/docmirror.Dockerfile`](../docker/docmirror.Dockerfile) är ett flerstegsbygge:
`toolchain` (Rust, rustfmt, clippy, cargo-chef), `planner` och `deps` (beroenden cachas
separat), `builder` (statisk binär), `lint`, `test`, `about-tool` och `licenses`
(licenstexter med cargo-about), `mock-openai` och standardsteget `runtime`. Profilen
`dev` kör verktygskedjan i `toolchain`-avbilden med källkoden bind-monterad.

Kontrollerna körs i tre lager: pre-commit-hooken bygger `lint` och `test`, CI bygger
`lint`, `test` och `runtime` med röktest, och
[`scripts/release-check.sh`](../scripts/release-check.sh) kör stegen a–k (git, compose,
bygge, integrationstester, end-to-end i `cpu` och `mock`, valfritt svg-worker, GPU, CPU-modeller och bevakning, och den fristående användarstacken).
Release-agenten ([`.claude/agents/release.md`](../.claude/agents/release.md)) kör
skriptet och skapar tagg och GitHub-release bara om allt är grönt. När releasen publiceras
bygger [`release.yml`](../.github/workflows/release.yml) avbilderna, publicerar dem på ghcr.io,
röktestar [`deploy/compose.yaml`](../deploy/compose.yaml) med dem och laddar upp användarfilerna
([0121](beslut/0121-leverans-ghcr-och-fristaende-compose.md)).

Mer: [utveckling/bygg-och-test.md](utveckling/bygg-och-test.md),
[specifikation.md, Bygge](../specifikation.md#bygge-och-utvecklingsmiljö).

## Compose-profiler

![Compose-profiler och vilka tjänster de startar](diagrams/profiler.svg)

Kommandona per profil står i [drift/kommandon.md](drift/kommandon.md); användarens fristående stack i [deploy/compose.yaml](../deploy/compose.yaml).

Bevakningstjänsterna (WP11) finns i profilerna `gpu` (`docmirror-watch`), `cpu`
(`docmirror-watch-cpu`), `cpu-vlm`/`cpu-vlm-vllm` (`docmirror-watch-cpu-vlm`) och `mock`
(`docmirror-watch-mock`), med `restart: unless-stopped` och hälsokontrollen
`healthcheck --watch`. Profilen `mock` har dessutom `docmirror-watch-live` och
`itest-watch` för det levande testet (namngiven volym som `SRC`, tmpfs-volym som `DST`).
Diagrammet ovan visar inte dem.
