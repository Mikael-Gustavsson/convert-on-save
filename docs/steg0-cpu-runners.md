# Steg 0 – Granite Docling V2 och Unlimited-SVG på CPU

Undersökt 2026-12-11 på Windows 11 + Docker Desktop (8 vCPU, 15,4 GiB RAM till Docker). Processorn är Intel Core Ultra 7 258V (Lunar Lake). Den har **AVX2 och AVX-VNNI men inte AVX-512 eller AMX**, och vLLM:s CPU-backend räknar AVX2 som "limited features". Ingen NVIDIA-GPU.

Märkning: **[mätt]** = kört i Docker på maskinen ovan. **[källa]** = läst i primärkälla. **[overifierat]** = slutsats som inte har körts.

Underlag: `docs/steg0-modeller.md` (pinnar, request-format) och `docs/steg0-docling-rs.md` (docling-rs-serve).

---

## 1. Sammanfattning

- **Granite Docling V2 500M fungerar på CPU, med korrekt svenska.** Den skannade sidan i `skannat-avtal.pdf` gav exakt rätt text med å, ä och Ö, på **14–16 s per sida** (lätt sida) och **134–172 s** för en tät sida med cirka 3 300 tecken. [mätt]
- **Två CPU-motorer är provkörda med exakt det request som docling-rs-serve skickar.** Båda gav identisk text på den skannade sidan:
  - `vllm/vllm-openai-cpu:v0.35.0`, officiell avbild, med `--enforce-eager`. Använder 7,4 GiB RAM och tar flera sidor samtidigt (2 sidor på 27 s).
  - Ett tunt transformers-API (~80 rader FastAPI) på `python:3.12-slim`. Använder 0,8 GiB RAM, är snabbast per sida men tar en sida i taget (2 sidor på 41 s).
- **docling-rs-serve (pinnad i compose) mot CPU-Granite gav en fullständig konvertering** av `skannat-avtal.pdf` med `pipeline=vlm`, båda sidorna rätt. **Ett nytt fel hittades:** i JSON-utdata är `prov` tomt för alla element (se 6.1). Felet beror på docling-rs 2.100.1 och den riktiga modellens DocLang-format, inte på CPU. Det slår ut `page=`-markörerna i `docmirror`.
- **Unlimited-SVG fungerar också på CPU men är långsamt.** Organisationsschemat (652 token) tog **146 s** med transformers (bf16, 7 tok/s, 11 GiB) och **236 s** med vLLM CPU (4,2 tok/s, 14,3 GiB, nära taket). Ett typiskt diagram på 5–15k token tar uppskattningsvis **12–60 min**. Det duger för ett litet bibliotek som körs över natten, inte för interaktiv användning. [mätt + extrapolerat]
- **En motor för båda modellerna:** `vllm-openai-cpu:v0.35.0` med Unlimited-SVG:s processor-patch servade båda modellerna (en process per modell). Därmed behövs inte vLLM 0.33.0 för SVG, åtminstone inte på CPU. [mätt]
- **Fjärrdrift:** inget hindrar att motorerna körs på en annan maskin, men `docmirror` saknar i dag stöd för API-nyckel och har inga CA-certifikat i avbilden (se avsnitt 5).

---

## 2. Granite Docling V2 på CPU: alternativ

Request som ska fungera (från docling-rs-serve, `docs/steg0-docling-rs.md` §5): `model`, text `<doclang>` före bilden, PNG som data-URL, `temperature: 0`, `max_tokens: 8192`, `skip_special_tokens: false`, `stop: ["</doclang>","<|end_of_text|>"]`, `include_stop_str_in_output: true`, och `mm_processor_kwargs: {"fine_route": true}` via `DOCLING_RS_VLM_EXTRA_BODY` (compose-standard för 500M).

| Alternativ | Fungerar? | Avbild | RAM | s/sida (8 vCPU) | Request-kompatibel | Kommentar |
|---|---|---|---|---|---|---|
| **(a) vLLM CPU** `vllm/vllm-openai-cpu:v0.35.0-x86_64@sha256:5af55dea0e78377c16e1c54d328e6a39134d62ea6c88374fd6bebe2918977a35` | **Ja** [mätt] | 1,83 GB komprimerad, 7,86 GB på disk (vLLM 0.35.0, torch 2.14.0+cpu, **transformers 5.25.1**, Python 3.14) | 6,7 GiB i vila, 7,4 GiB topp (KV 2 GiB) | 15 (lätt, varm), 27 (lätt, fin väg), 172 (tät, 1 326 token). Första anropet efter start: 107 s | Ja, allt, även `mm_processor_kwargs` med `--trust-request-mm-kwargs` | Kräver `--model-impl transformers` (fungerar på CPU) och **`--enforce-eager`**. Utan den fastnade uppvärmningen (torch.compile) i över 13 min på en kärna med 13–14 GiB RSS och swap, och avbröts. Med `VLLM_CPU_KVCACHE_SPACE=4` och standardprofilering gick minnet slut: "Available memory … less than requested memory for kv". Kör flera sidor samtidigt. |
| **(b) transformers + FastAPI** (bilaga A), `python:3.12-slim` + torch 2.14.0+cpu + transformers 5.23.0 | **Ja** [mätt] | 1,76 GB på disk | 0,53 GiB i vila, 0,80 GiB topp | 14 (lätt, grov), 16 (lätt, fin), 134 (tät, 1 326 token, ≈10 tok/s) | Ja (egen kod: stoppsträngar, `skip_special_tokens`, `mm_processor_kwargs` till processorn, `finish_reason`) | Snabbast per sida och lättast, men en sida i taget (lås) och egen kod att underhålla. Kan även köra täthetsroutern (`model.model.predict_fine_route`) i processen, vilket vLLM inte kan. [overifierat] |
| **(c) llama.cpp / Ollama** | Inte nu | – | – | – | – | Ingen officiell GGUF. Community-GGUF finns (`MohammadAminDHM/granite-docling-v2-500m-llama.cpp`, `gguf-org/granite-docling-v2-2b-gguf`, `lm-kit/…`), men arkitekturen finns bara i den öppna PR:en ggml-org/llama.cpp#33607. Stock-Ollama laddar den inte, täthetsroutern saknas och `llama-server` med bild är inte dokumenterat. [källa] Bloggen: "No GGUF or llama.cpp build exists yet". |
| **(d) docling-serve-cpu** `quay.io/docling-project/docling-serve-cpu:v1.41.0`, preset `granite_docling_v2_500m` i processen (profilen `docling-py`) | Troligen [overifierat] | ~ flera GB (inte hämtad) | ~1–2 GiB [overifierat] | ≈ (b) | Inte relevant (ingen HTTP-VLM, körs inline) | `uv.lock` i v1.41.0 låser `transformers 5.24.1` (≥ 5.23.0 krävs) och torch 2.14.1 cpu. Preseten har `default_engine_type=AUTO_INLINE`, som på CPU väljer transformers. Fördel: docling kör `fine_route="auto"` (täthetsroutern) med inline-transformers. Nackdel: synkrona anrop väntar högst `DOCLING_SERVE_MAX_SYNC_WAIT` (120 s), så använd `/async` eller höj värdet. Inte provkört av tidsskäl. |
| **(e) Bloggens förslag** (blog.authon.dev, 2026-12-01) | – | – | – | – | – | Bloggen rekommenderar docling-CLI (`docling --pipeline vlm --vlm-model granite_docling_v2_2b`, docling ≥ 2.155.0) eller rå transformers i bf16. Citat: "There are no CPU numbers anywhere. Transformers will load it on CPU, but a 2.5B decoder generating up to 16k tokens per page will be slow." Alla siffror i bloggen gäller GPU (H100), och CPU-servern visar den inte. Alternativ (b) och (d) är bloggens väg som server. |

**2B** (`ibm-granite/granite-docling-v2-2b@1188de9c…`) är inte provkörd. Vikterna är 5,37 GB i bf16 (bloggen), och decodern är cirka 5 gånger större än 500M:s. Uppskattning **[overifierat]**: cirka 2–3 tok/s på den här maskinen, alltså cirka 1 min för en lätt sida och 8–12 min för en tät. RAM cirka 7 GiB med (b) och cirka 12 GiB med vLLM. 2B saknar fin väg, så `DOCLING_RS_VLM_EXTRA_BODY` ska vara tom (compose gör redan så).

### 2.1 Mätningar (Granite 500M, revision `5c755096…`) [mätt]

Testsidor: (1) `skannat-avtal.pdf` sida 1, renderad med pymupdf i skala 2,0 (1191×1684 px, skannad med brus). (2) En tät svensk A4-sida som genererades för mätningen: 3 279 tecken ur `specifikation.md` "Arkitektur", Helvetica 9 pt, skala 2,0.

| Motor | Sida | Väg | Prompt-token | Utdata-token | Tid |
|---|---|---|---|---|---|
| transformers | skannad s. 1 | grov | 475 | 101 | 13,9 s |
| transformers | skannad s. 1 | fin | 1 819 | 101 | 16,2 s |
| transformers | tät | fin | 1 819 | 1 326 | 133,7 s |
| vLLM CPU | skannad s. 1 | grov (första anropet) | 475 | 101 | 107,1 s |
| vLLM CPU | skannad s. 1 | grov (varm) | 475 | 101 | 14,9 s |
| vLLM CPU | skannad s. 1 | fin | 1 819 | 101 | 26,7 s |
| vLLM CPU | tät | fin | 1 819 | 1 326 | 171,5 s |
| docling-rs → transformers | `skannat-avtal.pdf`, 2 sidor, `pipeline=vlm` | fin | – | 101 + 75 | 40,9 s |
| docling-rs → vLLM CPU | samma | fin | – | – | 26,8 s |

Kvalitet:
- **Skannad sida: 100 % rätt**, med båda motorerna och båda vägarna. Utdata: `TILLÄGGSAVTAL NR 7`, `Gäller lokalen på Storgatan 12 i Skellefteå.`, `Hyran höjs till 18 400 kronor per månad.`, `Övriga villkor i huvudavtalet gäller oförändrade.`, `Underskrift`. Sida 2: `NYCKELKVITTENS`, `Totalt 24 nycklar har lämnats ut till Björn Säterberg.`, `Undertecknat i Sundsvall den 3 juni 2024.`
- **Tät sida: likhet 0,983** (difflib, tecken) mot facit, med båda motorerna. Inget stycke föll bort. Felen är framför allt **å↔ä-förväxlingar** (cirka 4 av 69 diakriter, till exempel "atomära" → "atomåra") och tecken som `|`, `---` och `→` i källtexten. Svenska finns inte i modellkortets språklista (`steg0-modeller.md` 2.6). Felen är få men systematiska, och å/ä-förväxlingen påverkar sökbarheten (`rg atomära` missar).
- Den grova och den fina vägen gav identisk text på de här sidorna. Den fina vägen kostar 3,8 gånger fler prompt-token (1 819 mot 475), men bara några sekunder extra på CPU.

### 2.2 Modellens faktiska utdataformat [mätt]

Den riktiga modellen skriver lägen som **`<location value="49"/>`** (fyra per element), inte `<loc_49>`. Tokenizern innehåller 33 544 tillagda token, däribland `<location value="0"/>` … Mocken i `crates/mock-openai` och fixtures i `tests/fixtures/docling-responses/` bygger på handskriven DocLang och bör uppdateras med ett riktigt svar. Råsvaren från mätningen finns i scratchpad-katalogen. Kopiera dem till `tests/fixtures/` om de ska användas.

---

## 3. Unlimited-SVG på CPU

Modellen (`baidu/Unlimited-SVG@b6398465…`) består av 6,67 GB bf16-safetensors (3,3 miljarder parametrar). Språkdelen är DeepseekV2-MoE med 12 lager, 64 routade experter, 6 aktiva per token och 2 delade. Vision-delen är DeepEncoder (SAM-B + CLIP-L) på 2048×2048, vilket ger 1 024 vision-token. [källa: `config.json`]

| Väg | Fungerar? | Avbild | RAM | Mätt (organisationsschema.png) | Kommentar |
|---|---|---|---|---|---|
| **transformers 4.46.3 / torch 2.6.0 CPU** (README:s `infer_hf.py`, med `.cuda()` som no-op) | **Ja** [mätt] | `python:3.12-slim` + README:s pinnar, 1,6 GB | **11,1 GiB** (bf16) | Laddning 63 s, prefill 53 s, **652 token, 7,0 tok/s, 146 s totalt**, giltig SVG (2 134 B) | `modeling_unlimitedsvg.py` hårdkodar `.cuda()` (rad 505, 917–971) och `torch.autocast("cuda")`. Patchat genom att sätta `torch.Tensor.cuda` och `torch.nn.Module.cuda` till identitet, varpå autocast stängs av med en varning. fp32 (13,3 GB vikter) ryms inte bredvid något annat på 16 GB. Inget server-API: det behöver en wrapper som för Granite (bilaga A). |
| **vLLM CPU v0.35.0 + processor-patch** (bilaga B) | **Ja** [mätt] | 7,87 GB på disk | **14,3 GiB topp** (KV 1 GiB) | Start 64 s, TTFT 83 s, **640 token, 4,2 tok/s, 236 s totalt**, giltig SVG (2 003 B) | Första försöket (KV 2 GiB, `--max-model-len 32768`) **OOM-dödades** i prefill. Det fungerade med `VLLM_CPU_KVCACHE_SPACE=1 --max-model-len 16384 --max-num-batched-tokens 2048 --enforce-eager`, men då måste `max_tokens` vara högst cirka 15 000 (30 000 ger 400). `VLLM_USE_V2_MODEL_RUNNER=0` (README) **stoppar** v0.35.0: "Model Runner V1 has been removed". Patchen träffar samma konstanter i v0.35.0 (rad 28–30) som i v0.33.0. |
| llama.cpp / Ollama | Nej [källa] | – | – | – | Ingen GGUF, och DeepSeek-OCR-vision stöds inte. |

- Båda vägarna gav **samma OCR-fel** i `data-ocr`/`<text>`: "Lennart **Hågg**" (Hägg) och "**Användarsötd**" (Användarstöd). Resten var rätt (Förvaltningsorganisation, Förvaltningsråd, leds av Kerstin Ålund, Teknisk förvaltning). Felen kommer från modellen, inte från CPU-numeriken. Text i SVG ska därför inte ersätta Doclings OCR-text för sökning.
- **Extrapolering till 5–15k token** [overifierat]: med eager-attention sjunker hastigheten med längden (transformers gick från 9,9 till 7,0 tok/s mellan 200 och 650 token). Räkna med 3–6 tok/s, alltså **15–80 min per komplext diagram** och cirka 1 min prefill. Med `max_tokens` 30 000 krävs `--max-model-len 32768` och mer KV-minne än vad 16 GB räcker till med vLLM. Med transformers växer KV-cachen inom de 11 GiB.
- `docmirror`s `svg.timeout_secs` är 1 800 s. På CPU behövs i stället 3 600–7 200 s, eller ett lägre `svg.max_tokens`.

---

## 4. En motor för båda modellerna?

- **vLLM serverar en modell per process.** "Två modeller i en vLLM" betyder två `vllm serve`-processer, i två containrar eller bakom en router. Med `vllm/vllm-openai-cpu:v0.35.0` + patch (bilaga B) räcker **en avbild** för båda. Det är verifierat på CPU och gör vLLM 0.33.0 överflödig där. Om Unlimited-SVG också fungerar med vLLM 0.35.0 på GPU (`vllm/vllm-openai:v0.35.0`) är **[overifierat]** men troligt (samma `deepseek_ocr.py`-konstanter, samma arkitektur `DeepseekOCRForCausalLM` i registret).
- **RAM på 16 GB räcker inte för båda samtidigt i vLLM** (7,4 + 14,3 GiB). Alternativ: samtidigt med transformers-servrar (0,8 + 11 GiB), eller vLLM för Granite och SVG i ett separat pass. På en maskin med 32 GB eller mer går båda i vLLM.
- **En transformers-server för båda** är möjlig men kräver två olika transformers-versioner: Granite kräver ≥ 5.23, och Unlimited-SVG:s `custom_code` är skriven mot 4.46.3 och använder API:er som transformers själv varnar för att de tas bort (`seen_tokens`, `get_max_cache()`: "will raise error from v4.48"; logg från mätningen). Det innebär två virtuella miljöer, alltså i praktiken två containrar. vLLM 0.35.0 (transformers 5.25.1) har ingen sådan konflikt, eftersom Unlimited-SVG där går via vLLM:s egen DeepSeek-OCR-implementation, inte via `custom_code`.

---

## 5. Fjärrdrift (motorerna på en annan maskin)

Allt ovan är OpenAI-kompatibla HTTP-tjänster, så de kan lika gärna köras på en annan maskin, med CPU eller GPU. Det här behöver ändras:

**Motorsidan**
- vLLM: `--api-key <nyckel>` (eller `VLLM_API_KEY`). Då kräver alla `/v1/*`, även `GET /v1/models`, huvudet `Authorization: Bearer`. TLS: `--ssl-keyfile`/`--ssl-certfile`, eller en omvänd proxy (till exempel `caddy:2.11.9-alpine` som redan finns lokalt). [källa: vLLM CLI, overifierat här]
- `--host 0.0.0.0`, och en brandvägg som bara släpper in klientmaskinen.

**docling-rs-serve**
- `DOCLING_RS_VLM_ENDPOINT=https://host:port/v1`, `DOCLING_RS_VLM_API_KEY=<nyckel>` (skickas som `Authorization: Bearer`, verifierat mot en mock i `steg0-docling-rs.md` §5) och `DOCLING_RS_VLM_TIMEOUT` (600 s räcker för 500M på CPU, men höj till 1 200 s för 2B).
- Avbilden är Debian 13 och har `/etc/ssl/certs/ca-certificates.crt` [mätt]. En egen CA monteras ovanpå (eller som `SSL_CERT_FILE`). Om docling-rs respekterar `SSL_CERT_FILE` är **[overifierat]**.

**docmirror** (`FROM scratch`, ingen CA-bundle)
- `reqwest 0.13.5` med `rustls-platform-verifier 0.7.1` → `rustls-native-certs 0.8.5`/`openssl-probe` (Cargo.lock). På Linux läser de `SSL_CERT_FILE`/`SSL_CERT_DIR`. Hittas inga certifikat bygger `clients::http::build_client` en klient **utan rötter**, och då misslyckas alla https-anrop. Lösning: montera en CA-bundle read-only (`/etc/ssl/certs/ca-certificates.crt:ro`) och sätt `SSL_CERT_FILE` till den. **[overifierat]**: prova med en https-endpoint.
- **Det finns inget stöd för API-nyckel i `docmirror`** (`grep` gav inga träffar på `api_key`/`Authorization` i `crates/docmirror/src`). Det behövs `vlm.api_key` och `svg.api_key` (eller `*_API_KEY` i miljön, aldrig i TOML-filen som checkas in) som ger `Authorization: Bearer` på `GET /v1/models` (modellkontrollen) och på `svg-worker`-anropen.
- Tidsgränser: `vlm.timeout_secs` (600) räcker, `svg.timeout_secs` (1 800) räcker inte för SVG på CPU (se 3). `docling.timeout_secs` (900) och `document_timeout_secs` (600) gäller hela dokumentet: med 15–170 s per sida på CPU räcker 600 s till cirka 4–40 sidor, så höj för långa skannade PDF:er eller sätt dem per sidantal.
- **Nätet:** `backend` är `internal: true` (ingen utgående trafik). Både `docling` och `docmirror` behöver ett nät med utgång till fjärrmaskinen, till exempel ett nytt nät `remote` som bara de två är med i, i stället för `egress`.

---

## 6. Rekommendation

**Granite 500M på CPU: `vllm/vllm-openai-cpu:v0.35.0` med `--enforce-eager`** som profilen `cpu-vlm`. Skälen: officiell och pinnad avbild, ingen egen kod, samma motor och samma flaggor som GPU-vägen (`--model-impl transformers`, `--trust-request-mm-kwargs`), flera sidor samtidigt och mätt identisk text. Det kostar 7–8 GiB RAM och 81 s start, och första anropet efter start tar cirka 100 s. **Plan B på maskiner med ≤ 16 GB eller där SVG ska gå samtidigt:** transformers-servern i bilaga A (0,8 GiB, något snabbare per sida).

**Unlimited-SVG på CPU** går bara för små bibliotek och som ett separat nattpass: transformers-vägen (11 GiB, 7 tok/s) eller vLLM CPU (14 GiB, 4 tok/s, risk för OOM på 16 GB). Ett bättre alternativ är att köra `svg-worker` på en fjärrmaskin med GPU via punkt 5, eller att stänga av SVG (`svg.enabled = false`) och behålla originalrastret.

### 6.1 Problem som hittades: tom proveniens i VLM-vägen [mätt]

docling-rs-serve 2.100.1 + riktig Granite-utdata ger ett DoclingDocument där `pages` har rätt antal sidor (`"1"`, `"2"`) men **alla `texts[*].prov` är `[]`**. docling.rs `vlm.rs` lindar svaret i `<doclang version="0.7">` och läser det med `DoclangBackend`, och `<location value="N"/>`-lägena blir ingen proveniens. Konsekvens: `docmirror`s mapper (`clients/docling/mapper.rs`, `set_loc`, `prov[0].page_no`) sätter **inga `page=`-markörer** för dokument som går VLM-vägen. Markdown från docling-rs har däremot rätt sidbrytningar med `md_page_break_placeholder` (verifierat: `<!-- page -->` mellan sida 1 och 2). Möjliga lösningar: (1) en sida per anrop (`pages=N-N`), där `docmirror` sätter sidan själv; (2) använd sidbrytningsmarkören i `to=md`; (3) rapportera felet upstream. Detta gäller GPU-vägen lika mycket som CPU-vägen.

### 6.2 Förslag till compose (`cpu-vlm`) [overifierat som compose, kommandona är mätta]

```yaml
  granite-vlm-cpu:
    image: vllm/vllm-openai-cpu:v0.35.0-x86_64@sha256:5af55dea0e78377c16e1c54d328e6a39134d62ea6c88374fd6bebe2918977a35
    profiles: [cpu-vlm]
    networks:
      backend:
        aliases: [granite-vlm]          # docling och docmirror använder samma URL som i gpu-profilen
    shm_size: 2g
    environment:
      HF_HOME: /models/hf
      HF_HUB_OFFLINE: "1"
      VLLM_CPU_KVCACHE_SPACE: "2"       # GiB; 4 gav OOM vid start på 16 GB
    volumes: [models:/models]
    command:
      - ibm-granite/granite-docling-v2-500m
      - --served-model-name=ibm-granite/granite-docling-v2-500m
      - --revision=5c755096c2bda47ca448794fb842f758dd959a58
      - --model-impl=transformers
      - --enforce-eager                 # utan: uppvärmningen hänger >13 min
      - --max-model-len=12288
      - --max-num-batched-tokens=8192
      - --mm-processor-cache-gb=0
      - --limit-mm-per-prompt={"image":1}
      - --trust-request-mm-kwargs
      - --host=0.0.0.0
      - --port=8000
    healthcheck:
      test: ["CMD", "curl", "-fsS", "http://localhost:8000/v1/models"]
      start_period: 180s
```

- `x86_64`-digesten ovan är den som provkördes. Index (multi-arch) för `v0.35.0`: `sha256:b7ab9181b53ef5c88629acc750b1a701658b92aa10c4d916cca53d7282308710`.
- `--max-num-seqs 1` användes inte i det slutliga Granite-testet. Låt vLLM köra 2 sidor samtidigt (docling-rs `--concurrency 2`).
- `fetch-models` kan återanvändas (samma HF-cache-layout). Under mätningen användes volymen `cpu-models` (`HF_HOME=/models/hf`).
- `docling` behöver ingen ändring: compose sätter redan `DOCLING_RS_VLM_ENDPOINT=http://granite-vlm:8000/v1` och `fine_route` via `GRANITE_FINE_ROUTE`. Profilen `cpu-vlm` måste läggas till i `docling`s och `docmirror`s `profiles`, och `granite-vlm` får inte startas samtidigt.
- `GRANITE_MODEL=2b` på CPU är inte provkört. Samma kommando med 2B-repo och 2B-revision, utan `--trust-request-mm-kwargs`, med mer RAM (cirka 12 GiB) och `DOCLING_RS_VLM_TIMEOUT` ≥ 1200.

Windows-not: i Git Bash skrivs `-e HF_HOME=/models/hf` om till `C:/Program Files/Git/models/hf` om inte `MSYS_NO_PATHCONV=1` är satt. Första nedladdningen hamnade därför i containerns filsystem och inte i volymen.

---

## 7. Risker

1. **Svenska:** å↔ä-förväxlingar i tät text (Granite) och i diagramtext (Unlimited-SVG). Få, men de slår mot exakt sökning. Svenska saknas i modellkortet.
2. **Tom `prov` i VLM-vägen** (6.1) tar bort sidmarkörer. Det måste lösas före release, oavsett CPU eller GPU.
3. **vLLM CPU på AVX2:** officiellt "limited features". Utan `--enforce-eager` hänger starten. Starten är minneskänslig (KV-utrymmet reserveras utöver profileringen). Det första anropet efter start är cirka 7 gånger långsammare.
4. **Minne:** 16 GB räcker för Granite eller SVG i vLLM, inte för båda. SVG i vLLM låg 1 GiB från taket.
5. **SVG-tid:** 15–80 min per komplext diagram på CPU. Tidsgränser och `max_tokens` måste anpassas, annars blir resultatet reservbild efter timeout.
6. **Egen kod (alternativ b):** transformers-servern är ~80 rader, men den är vår att underhålla (stoppsträngar, `finish_reason`, felkoder).
7. **Fjärrdrift:** `docmirror` saknar API-nyckel och CA-rötter i dag. `backend` är `internal`.
8. **Täthetsroutern** körs fortfarande inte (vLLM-servern kan inte). `fine_route: true` på alla sidor kostade bara cirka 2–12 s extra per sida på CPU. Behåll det.

---

## 8. Kvarlämnat efter mätningen

- Volym **`cpu-models`** (7,3 GB): `ibm-granite/granite-docling-v2-500m@5c755096…` och `baidu/Unlimited-SVG@b6398465…` under `/models/hf/hub`.
- Avbilder: `vllm/vllm-openai-cpu:v0.35.0-x86_64` (7,86 GB), `granite-cpu-tf:local` (1,76 GB, bilaga A), `unlimited-svg-cpu:local` (1,6 GB, transformers 4.46.3 + `infer_cpu.py`), `unlimited-svg-vllm-cpu:local` (7,87 GB, bilaga B; delar lager med vLLM-avbilden).
- Alla testcontainrar och nätet `cpu-test` är borttagna.

---

## Bilaga A – transformers-server för Granite (provkörd)

`Dockerfile`:
```dockerfile
FROM python:3.12-slim
RUN pip install --no-cache-dir --root-user-action=ignore \
      --index-url https://download.pytorch.org/whl/cpu torch==2.14.0 torchvision \
 && pip install --no-cache-dir --root-user-action=ignore \
      transformers==5.23.0 fastapi uvicorn pillow
COPY server.py /app/server.py
WORKDIR /app
USER 65532:65532
ENV HF_HOME=/models/hf HF_HUB_OFFLINE=1
EXPOSE 8000
CMD ["uvicorn", "server:app", "--host", "0.0.0.0", "--port", "8000"]
```
(Byggt med torchvision 0.29.2+cpu, tokenizers 0.23.3. Pinna fastapi, uvicorn och pillow vid införande.)

`server.py` (kärnan; miljö: `MODEL_ID`, `MODEL_REVISION`, `SERVED_MODEL_NAME`, `DTYPE=bf16|fp32`, `THREADS`):
```python
processor = AutoProcessor.from_pretrained(MODEL_ID, revision=REVISION)
model = AutoModelForImageTextToText.from_pretrained(MODEL_ID, revision=REVISION, dtype=DTYPE).eval()

@app.post("/v1/chat/completions")
def chat(req: dict):
    # samla text och en data:-URL-bild ur messages (ordning text/bild spelar ingen roll)
    messages = [{"role": "user", "content": [{"type": "image"}, {"type": "text", "text": text}]}]
    prompt = processor.apply_chat_template(messages, add_generation_prompt=True)
    inputs = processor(text=prompt, images=[image], return_tensors="pt", **(req.get("mm_processor_kwargs") or {}))
    gen = dict(max_new_tokens=int(req.get("max_tokens") or 8192), do_sample=False)
    if req.get("stop"):
        gen |= {"stop_strings": req["stop"], "tokenizer": processor.tokenizer}
    with lock, torch.inference_mode():
        out = model.generate(**inputs, **gen)
    new = out[0, inputs["input_ids"].shape[1]:]
    content = processor.decode(new, skip_special_tokens=bool(req.get("skip_special_tokens", True)))
    # ta bort stoppsträngen om include_stop_str_in_output saknas; finish_reason = length|stop
```
Plus `GET /v1/models` (returnerar `SERVED_MODEL_NAME`, som behövs för `docmirror`s modellkontroll) och `GET /health`. Hela filen (78 rader) användes vid mätningen och ska checkas in under `docker/` om alternativet väljs.

## Bilaga B – vLLM CPU med Unlimited-SVG-patch (provkörd)

```dockerfile
FROM vllm/vllm-openai-cpu:v0.35.0-x86_64@sha256:5af55dea0e78377c16e1c54d328e6a39134d62ea6c88374fd6bebe2918977a35
RUN python3 - <<'EOF'
import re, pathlib, vllm
path = pathlib.Path(vllm.__file__).parent / "transformers_utils/processors/deepseek_ocr.py"
source = path.read_text()
for name, value in {"BASE_SIZE": 2048, "IMAGE_SIZE": 2048, "CROP_MODE": False}.items():
    source, count = re.subn(rf"^{name} = .+$", f"{name} = {value}", source, flags=re.M)
    if count != 1:
        raise RuntimeError(f"Cannot configure {name}")
path.write_text(source)
EOF
```
(Sökvägen i avbilden: `/opt/venv/lib/python3.14/site-packages/vllm/…`, Python 3.14.)

Start (mätt, 16 GB):
```bash
docker run -v cpu-models:/models -e HF_HOME=/models/hf -e HF_HUB_OFFLINE=1 -e VLLM_CPU_KVCACHE_SPACE=1 --shm-size 1g \
  unlimited-svg-vllm-cpu:local baidu/Unlimited-SVG --revision b639846504cd82058351bd2db65da17c4a848b6c \
  --served-model-name Unlimited-SVG --trust-remote-code --enforce-eager --no-enable-prefix-caching \
  --mm-processor-cache-gb 0 --limit-mm-per-prompt '{"image":1}' --max-model-len 16384 \
  --max-num-batched-tokens 2048 --max-num-seqs 1 --host 0.0.0.0 --port 8000
```
Anropet är som i `steg0-modeller.md` 1.5 (stream, `temperature 0`, `top_k 0`), men med `max_tokens` ≤ 15 000 vid `--max-model-len 16384`.

## Källor

- https://blog.authon.dev/run-granite-docling-v2-locally-2b (2026-12-01)
- https://docs.vllm.ai/en/latest/getting_started/installation/cpu/ ("`avx512f` (Recommended), `avx2` (Limited features)")
- https://docs.vllm.ai/en/latest/models/hardware_supported_models/cpu/ (DeepSeek-OCR och Granite Docling är inte listade som validerade)
- Docker Hub API `vllm/vllm-openai-cpu` taggar (v0.35.0, 2026-12-08)
- https://huggingface.co/baidu/Unlimited-SVG (revision `b6398465…`: `config.json`, `modeling_unlimitedsvg.py`), https://github.com/baidu/Unlimited-SVG `infer_hf.py` @ `d6460dc1…`
- HF-sökning `granite-docling-v2` (GGUF-varianter), https://huggingface.co/MohammadAminDHM/granite-docling-v2-500m-llama.cpp
- docling-serve v1.41.0 `uv.lock` (transformers 5.20.2/5.24.1), docling.rs v2.100.1 `crates/docling/src/vlm.rs`
- vLLM v0.33.0 och v0.35.0 `vllm/transformers_utils/processors/deepseek_ocr.py`
