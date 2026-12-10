# Steg 0.3 – `docling-rs-serve` (Rust-porten av Docling)

Undersökt 2026-12-10 på Windows 11 + Docker Desktop 29.7.2, **endast CPU** (ingen NVIDIA-GPU). Allt nedan är verifierat genom körning om inget annat anges ("**Ej verifierat**").

Råsvar (mockdata för enhetstester) finns i `tests/fixtures/docling-responses/`, indata och genereringsskript i `tests/fixtures/probe-inputs/`.

## 1. Avbild och version

| | |
|---|---|
| Pinnad avbild (CPU) | `ghcr.io/docling-project/docling-rs-serve:2.100.1@sha256:841d005249abb312f6b3a2f1d17d01cddec44323ddb8511d9f26152e140cce4c` |
| Release | docling.rs `v2.100.1` (2026-12-05, senaste vid undersökningen), git-revision `d454ad173d2d4d7aa64050191bd9e154ecaf6153` |
| Plattformar | `linux/amd64`, `linux/arm64` (digest ovan är multi-arch-index) |
| Storlek | 1,2 GB komprimerat, 3,12 GB på disk. Modellerna (layout, TableFormer, PP-OCR, figurklassificerare) och Tesseract 5.5.3 med 125 språk ingår. |
| CUDA-variant | `ghcr.io/docling-project/docling-rs-serve-cuda:2.100.1` finns (CUDA 13 + cuDNN 9, endast amd64). **Ej verifierad**: ingen GPU. |
| Taggschema | `X.Y.Z`, `vX.Y.Z`, `X.Y`, `latest`. Release ungefär varannan dag, så pinna alltid med digest. |

## 2. Körning

- Standardkommando: `docling-serve --addr 0.0.0.0:5001 --warmup`, port **5001/tcp**.
- Inbyggd `HEALTHCHECK`: `curl -f http://localhost:5001/ready` (curl finns i avbilden).
- Kör som root som standard, men **fungerar med `--user 10001:10001 --read-only --tmpfs /tmp`** (verifierat).
- Uppvärmningen tar cirka 2 s. `/ready` svarar 200 efter cirka 4 s. RSS ligger på 300–820 MB efter några konverteringar.
- Inga nödvändiga miljövariabler i CPU-profilen. Relevanta variabler:

| Variabel / flagga | Betydelse |
|---|---|
| `DOCLING_RS_VLM_ENDPOINT`, `DOCLING_RS_VLM_MODEL`, `DOCLING_RS_VLM_API_KEY` | VLM-endpointen låses på serversidan. Requesten skickar då bara `pipeline=vlm`. Det kräver inte `--allow-url-fetch` och fungerar mot en privat Docker-IP (verifierat mot en mock). |
| `DOCLING_RS_VLM_TIMEOUT` (600 s), `DOCLING_RS_VLM_EXTRA_BODY`, `DOCLING_RS_VLM_DEBUG` | VLM-finjustering |
| `DOCLING_RS_OCR_ENGINE` (`ppocr`\|`tesseract`), `DOCLING_RS_OCR_LANG` | Standard för OCR-motor och -språk |
| `--concurrency N` (2), `--max-body-mb` (256), `--queue-size` (16), `--result-ttl` (600 s) | Kapacitet |
| `--api-key` / `DOCLING_SERVE_API_KEY` | Kräver `X-Api-Key` på `/v1/*` |
| `--allowed-pipelines`, `--default-pipeline` / `DOCLING_SERVE_ALLOWED_PIPELINES` | Policy för vilka pipelines en request får välja |
| `--no-ui` | Stänger av testformuläret på `/` |

Compose-skiss:

```yaml
docling:
  image: ghcr.io/docling-project/docling-rs-serve:2.100.1@sha256:841d0052…
  user: "10001:10001"
  read_only: true
  tmpfs: [/tmp]
  command: ["docling-serve", "--addr", "0.0.0.0:5001", "--warmup", "--no-ui"]
  environment:                       # endast i gpu-profilen
    DOCLING_RS_VLM_ENDPOINT: http://granite-vlm:8000/v1
    DOCLING_RS_VLM_MODEL: ibm-granite/granite-docling-v2-500m
  networks: [backend]
```

## 3. Endpoints

OpenAPI 3.1 hämtas från `GET /openapi.yaml` och är sparad som `fixtures/docling-responses/openapi.yaml`. `/openapi.json` och `/docs` ger 404.

| Route | Syfte |
|---|---|
| `GET /health` | `{"status":"ok"}` (liveness) |
| `GET /ready` | `{"status":"ready","models":"warm"}`, 503 tills uppvärmningen är klar |
| `GET /v1/config` | Policyer, modeller och `tesseract_languages` (innehåller `swe`) |
| `GET /metrics` | Prometheus |
| **`POST /v1/convert`** | Egen (native) route, synkron. Svaret är *rå* Markdown eller *rå* DoclingDocument-JSON. |
| `POST /v1/convert/async` → `GET /v1/status/{id}` → `GET /v1/result/{id}` | Samma request som ett jobb |
| `POST /v1/convert/file`, `/v1/convert/source` (+`/async`), `GET /v1/status/poll/{id}`, `/v1alpha/…` | Python-`docling-serve`-kompatibla routes |
| `POST /v1/chunk/{hybrid,hierarchical}/…` | Chunkning (används inte av oss) |

### 3.1 Native: `POST /v1/convert`

Requesten är `multipart/form-data` med delen **`file`**, som *måste* ha ett `filename`. Alternativet är en JSON-body med `sources` (base64) eller `url`. Optioner skickas som query-parametrar **eller** multipart-textfält (body-värdet vinner).

```bash
curl -F file=@pdf-2-pages.pdf -F to=json -F do_picture_classification=true \
     -F do_picture_ocr=true http://docling:5001/v1/convert
```

Svar:

- `to=md`: `200 text/markdown`, rå text som strömmas.
- `to=json`: `200 application/json`, ett DoclingDocument (schema `1.12.0`) och, för PDF och bild, en extra toppnyckel `confidence`.
- Header `X-Docling-Confidence: {"parse_score":1.0,"layout_score":0.77,…,"mean_grade":"good","low_grade":"fair"}` (PDF och bild).
- `X-Docling-Status: partial_success` + `X-Docling-Errors` vid `document_timeout` eller sidfel i VLM (enligt dokumentationen, **ej verifierat**).
- Fel ges som `{"error": "...", "detail": "..."}`:
  - 400 (felaktig option, t.ex. `ocr_lang=sv`, eller `pipeline=vlm` utan endpoint)
  - 422 (okänd filändelse `.bin`, eller en request-angiven `vlm_endpoint` utan `--allow-url-fetch`)
  - Okända optioner ignoreras tyst (200).
- Formatet avgörs av filnamnets ändelse. Utan ändelse sniffas innehållet (en PDF utan ändelse gick bra). Fel ändelse (`x.docx` med PDF-innehåll) gick också bra, så innehållet verkar vinna.

Async (verifierat):

```
POST /v1/convert/async?to=json   → {"task_id":"2ccc…","task_status":"pending"}
GET  /v1/status/{id}             → {"task_id":"…","task_status":"success","progress":{"documents_total":1,"completed_pages":2,"total_pages":2,…}}
GET  /v1/result/{id}             → samma body som det synkrona svaret (kan hämtas flera gånger inom result-ttl)
```

### 3.2 Python-kompatibelt: `POST /v1/convert/file`

Multipart-delen heter `files` (kan upprepas). Upstreams optionsnamn används: `to_formats` (upprepas), `image_export_mode`, `do_ocr`, `force_ocr`, `ocr_engine`, `ocr_lang`, `pipeline`, `md_page_break_placeholder`, `target_type=zip` osv.

```json
{"document":{"filename":"docx-with-image.docx","md_content":"…","json_content":{…DoclingDocument…},
 "html_content":null,"text_content":null,"doctags_content":null,"doclang_content":null},
 "status":"success","errors":[],"processing_time":0.0157,"timings":{}}
```

Ett misslyckat dokument ger ändå HTTP 200 med `status:"failure"` och `errors[0].error_message`. `target_type=zip` ger `application/zip` med `<stem>.md` och `<stem>.json`, **men inga bildfiler**.

## 4. Optioner (wire-namn i native-routen)

| Behov | Option | Kommentar |
|---|---|---|
| Utformat | `to=md\|json\|html\|text\|dclx\|chunks\|images…` | Ett format per anrop. För md + json behövs två anrop, alternativt md-rendering i docmirror från JSON. |
| Bilder | `images=placeholder\|embedded` | **`referenced` finns inte** (400 i native). I compat-routen behandlas `image_export_mode=referenced` som placeholder. `to=json` har `embedded` som standard. |
| OCR av/på | `no_ocr=true` (native), `do_ocr=false` (compat), `force_ocr` | |
| OCR-motor/språk | `ocr_engine=ppocr\|tesseract`, `ocr_lang` | PP-OCR godtar bara `en`/`ch` (övrigt ger 400). Tesseract godtar `swe` och även `sv` (BCP-47), samt kombinationer som `swe+eng`. |
| Textlager först | `text_layer_only=auto` | Textlagret används när det finns, annars hela ML-flödet med OCR. |
| Sidintervall | `pages=A-B` | |
| Timeout | `document_timeout` (s) | Ger delresultat |
| Pipeline | `pipeline=standard\|vlm` | Per request, på samma server. |
| VLM | `vlm_endpoint`, `vlm_model`, `vlm_api_key`, `vlm_prompt`, `vlm_max_tokens` (8192) | Endpoint per request kräver `--allow-url-fetch`. **Lås den på serversidan i stället.** |
| Bildklassificering | `do_picture_classification=true` | 26 klasser (DocumentFigureClassifier). Ger effekt bara på PDF-figurer, se §6. |
| Bild-OCR | `do_picture_ocr=true`, `picture_ocr_min_side` (32), `picture_ocr_classes` | Text i bilder, även i DOCX |
| Bildbeskrivning via VLM | `do_picture_description`, `picture_description_endpoint/model/mode=caption\|ocr` | **Ej verifierat** |
| Sidbilder | `page_images=true` (compat: `generate_page_images`) | `pages."N".image` (PNG, 144 dpi) |
| Bildupplösning | `images_scale` (0,1–4,0, standard 2,0 = 144 dpi) | |
| Sidbrytning i md | `md_page_break_placeholder` | Fungerar i båda routerna (verifierat med `<!-- page -->`) |
| Rasterisera PDF-sidor | `to=images&pages=1&scale=2.0` | `{"pages":[{"page":1,"width":1191,"height":1684,"png_base64":"…"}]}` |

## 5. VLM-vägen (verifierad mot en mock av OpenAI-servern)

Med `DOCLING_RS_VLM_MODEL=ibm-granite/granite-docling-v2-500m` skickar docling-rs per sida `POST {endpoint}/chat/completions` med headern `Authorization: Bearer <key>`:

```json
{"model":"ibm-granite/granite-docling-v2-500m","temperature":0,
 "messages":[{"role":"user","content":[{"type":"text","text":"<doclang>"},
   {"type":"image_url","image_url":{"url":"data:image/png;base64,…"}}]}],
 "max_tokens":8192,"skip_special_tokens":false,
 "stop":["</doclang>","<|end_of_text|>"],"include_stop_str_in_output":true}
```

(sparad som `vlm-outgoing-request.json`)

- Prompt och stoppsträngar väljs automatiskt för modellnamn som matchar `granite-docling-v2*`.
- DocLang-svaret parsas till DoclingDocument med `prov` och bbox (från `<loc_N>`).
- En PNG-indata skickas som den är.
- **Ej verifierat**: riktig Granite Docling V2 i vLLM. Mockens DocLang var handskriven. Kör om testet mot `granite-vlm` när GPU finns.

## 6. Bildhantering

Bilder levereras **endast som `data:`-URI (base64) i JSON**, under `pictures[i].image.uri`, aldrig som separata filer eller URL:er. I Markdown blir de `<!-- image -->` (placeholder) eller `![Image](data:image/png;base64,…)` (embedded).

```
pictures[i].self_ref                 "#/pictures/0"
pictures[i].label                    "picture"
pictures[i].image.mimetype           "image/png"   (alltid PNG i våra test)
pictures[i].image.dpi                72 (DOCX) | 144 (PDF-utsnitt)
pictures[i].image.size.{width,height} pixlar
pictures[i].image.uri                "data:image/png;base64,…"
pictures[i].prov[]                   sidposition (bara PDF och bild)
pictures[i].captions[] → {"$ref":"#/texts/N"}   (label "caption")
pictures[i].meta.description         {"created_by":"ppocr","text":"Källa\nMål"}   (do_picture_ocr)
pictures[i].meta.classification.predictions[]  {"class_name","confidence","created_by":"DocumentPictureClassifier"} sorterade fallande
pictures[i].annotations[]            äldre format: {"kind":"classification","predicted_classes":[…]} / {"kind":"description","text":…}
```

Observationer:

- **DOCX + PNG**: den inbäddade PNG:n kommer tillbaka **byte-identisk** (samma SHA-256 som originalet).
- **DOCX + JPEG**: **omkodas till PNG** (14 kB JPEG blev 134 kB PNG). Originalrastret går alltså förlorat. Om originalet krävs (spec, "originalraster") måste docmirror hämta det ur DOCX-zippen (`word/media/*`) självt, eller acceptera PNG.
- **PDF**: figurerna är *renderade utsnitt* av sidan (PNG, 144 dpi), inte de inbäddade originalbilderna. Bildtexten länkas via `captions`.
- **Klassificering**: fungerade på PDF-figurer (flödesschemat blev `flow_chart` 0,48, det syntetiska "fotot" blev `other` 0,32). **Ingen klassificering på DOCX-bilder** (`meta.classification` saknas). `do_picture_ocr` fungerade däremot på DOCX.
- En fristående PNG ger ingen `pictures[]`-post, bara OCR-text. Det blå ritade rektangeln i testbilden upptäcktes inte som figur.
- `images=placeholder` med `to=json` tar bort `image` helt från bildposten.

## 7. Proveniens (JSON-sökvägar)

```
texts[i].prov[0].page_no                     1-baserat
texts[i].prov[0].bbox.{l,t,r,b}              punkter (1/72 tum)
texts[i].prov[0].bbox.coord_origin           "BOTTOMLEFT" (t > b)
texts[i].prov[0].charspan                    [start, slut]
tables[i].prov / pictures[i].prov            samma form
pages."N".size.{width,height}                sidstorlek i punkter (bild: pixlar)
pages."N".image                              med page_images=true
body.children[] → {"$ref":"#/texts/0"} …     läsordning (träd via parent/children)
confidence.pages."N".{mean_grade,ocr_score,…} per sida (PDF/bild)
```

- **DOCX** har `prov: []` och `pages: {}`. Där finns inga sidnummer, vilket stämmer med Python-Docling.
- **PNG** behandlas som en sida (`page_no: 1`, storlek i pixlar).
- `origin.filename` saknar filändelse, och `origin.mimetype` är alltid `"text/plain"`. Det är felaktigt, så lita inte på fältet.
- `origin.binary_hash` ändrades mellan anrop med samma fil (olika filnamn). Det är ingen innehållshash, så docmirror ska räkna SHA-256 själv.
- Markdown från native-routen saknar sidmarkörer om man inte skickar `md_page_break_placeholder`.

## 8. Svenska

| Fall | Resultat |
|---|---|
| DOCX (native) | Perfekt: å ä ö Å Ä Ö, rubriker, tabell |
| PDF med textlager | Perfekt, inklusive `ÅÄÖ åäö éü` |
| PNG med text (standard PP-OCR, `en`) | Perfekt: "Räksmörgås på Åland", "Över ån går tåget" |
| Skannad PDF (bild-PDF 144 dpi, lätt roterad), PP-OCR | Brödtexten är perfekt. Raden med fristående versaler `ÅÄÖ åäö éü` blev `AÃÖ đãö éü`. |
| Skannad PDF, `ocr_engine=tesseract&ocr_lang=swe` | Brödtexten är perfekt, `ÅÄÖ åäöd éö` (nästan rätt) |
| VLM (Granite Docling V2) | **Ej verifierat** (ingen GPU) |

Slutsats: för skannade svenska dokument på CPU-vägen bör `ocr_engine=tesseract&ocr_lang=swe+eng` användas. PP-OCR klarar löpande svensk text bra men tappar diakritiska tecken på isolerade tecken.

## 9. Tider (CPU, 8 kärnor, varm server)

| Indata | md | json |
|---|---|---|
| DOCX med bild | 0,23 s | 0,23 s |
| PDF, 2 sidor, text | 0,80 s | 0,87 s |
| PDF med 2 figurer + klassificering + bild-OCR | 0,55 s (md) | 1,28 s |
| PNG med text (OCR) | 2,1 s | 1,7 s |
| Skannad PDF, 1 sida (PP-OCR / Tesseract) | 1,4 s | |
| `text_layer_only=auto` på text-PDF | 0,21 s | |

## 10. Skillnader mot Python-`docling-serve`

| | docling-rs-serve 2.100.1 | Python docling-serve |
|---|---|---|
| Native route | `/v1/convert`, multipart `file`, `to=`, rå body | finns inte |
| Compat route | `/v1/convert/file` (`files`, `to_formats`, `ConvertDocumentResponse`) är kompatibel | originalet |
| `image_export_mode=referenced` | **Stöds inte** (blir placeholder, ingen artifacts-mapp i zip) | Stöds (zip med bildfiler) |
| `doctags_content` | alltid `null` (`doclang_content` finns i stället) | DocTags |
| PP-OCR-språk | bara `en`/`ch`. Tesseract har 125 språk inklusive `swe`. | EasyOCR/RapidOCR/Tesseract |
| `ocr_engine=easyocr/rapidocr` | mappas till inbyggd PP-OCR | riktiga motorer |
| Okända optioner (`pdf_backend`, `table_mode`, preset-knappar för bildbeskrivning) | accepteras och ignoreras | |
| Extra | `confidence`, `X-Docling-Confidence`, `to=images`, `text_layer_only=auto`, `do_picture_ocr`, `progress` i status | |
| Callbacks | 422 | stöds |

## 11. Rekommendationer för Rust-adaptern (`docmirror`)

1. **Använd native-routen `POST /v1/convert` med `to=json`** och multipart-delen `file`. Rendera Markdown i docmirror från DoclingDocument, eller gör ett andra anrop med `to=md` (billigt för DOCX men dubblar PDF-tiden). Bara JSON ger proveniens, bilder och klassificering i ett och samma svar. För `py`-backenden används `/v1/convert/file` med `to_formats=json&to_formats=md`, och man läser `document.json_content` och `document.md_content`. Abstraktionen kan bli `trait DoclingBackend { fn convert(&self, bytes, filename, opts) -> DoclingDoc }`, så att båda backend-varianterna landar i samma `serde`-modell av DoclingDocument.
2. **Filnamn**: skicka ett ASCII-namn med rätt ändelse, t.ex. `input.pdf`. UTF-8 i `filename=` fungerar, men `filename*=` ensam ger 400. docmirror har ändå originalnamnet.
3. **Bilder**: begär `images=embedded`, avkoda `pictures[].image.uri` (base64), hasha och skriv till `_assets/`. Räkna med att allt är PNG. Behövs originalrastret för DOCX/PPTX (JPEG) får docmirror läsa `word/media/*` självt.
4. **Klassificering**: skicka `do_picture_classification=true`. Använd `meta.classification.predictions[0]` (lita inte på `annotations`). För DOCX-bilder saknas klassificering, så där behövs en egen heuristik, alternativt att bilden skickas som fristående PNG (ej verifierat om det klassificeras).
5. **Text i bilder**: `do_picture_ocr=true` ger `meta.description.text`.
6. **OCR**: CPU-profilen ska använda `ocr_engine=tesseract&ocr_lang=swe+eng` (kontrollera `+`-syntaxen mot `/v1/config`; endast `swe` är verifierat). Använd `text_layer_only=auto` som snabbväg.
7. **VLM**: lås `DOCLING_RS_VLM_ENDPOINT` och `DOCLING_RS_VLM_MODEL` i compose. docmirror skickar bara `pipeline=vlm` per dokument och ska inte kräva `--allow-url-fetch`.
8. **Robusthet**: sätt `document_timeout` och läs `X-Docling-Status`. Vid lång körning: använd `/v1/convert/async` och polla `/v1/status/{id}`. Felbody `{error, detail}`: 400 och 422 är permanenta fel (`unsupported`/`failed`), medan 429 och 503 (köen eller minnesvakten) ska försöka om med backoff.
9. **Lägesmarkörer**: utgå från `prov[0].page_no` och `bbox` (BOTTOMLEFT, punkter). Normalisera till TOPLEFT med hjälp av `pages."N".size.height` om specen vill det.
10. **Hälsa**: `depends_on: condition: service_healthy` mot den inbyggda healthchecken (`/ready`).
11. Pinna `2.100.1@sha256:841d0052…`, och lägg fixtures från `tests/fixtures/docling-responses/` som golden-filer för serde-modellen. Stora base64-bilder i fixturerna är ersatta med en giltig 1×1-PNG (`pdf-with-images.classified.json`, `docx-with-jpeg.json`, `pdf-2-pages.page-images.json`, `to-images.json`), och klassificeringslistorna är kortade till topp 5.

## Ej verifierat

- CUDA-avbilden och GPU-prestanda.
- Riktig Granite Docling V2 via vLLM (endast mock), samt svensk VLM-kvalitet.
- `do_picture_description` mot en VLM-endpoint.
- `partial_success`-headrar och 429/503-beteende.
- PPTX, XLSX och HTML (inte testade, men stöds enligt dokumentationen).
- `ocr_lang=swe+eng` (flerspråk).
