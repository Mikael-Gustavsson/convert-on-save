# Steg 0 – modeller, avbilder och API:er (pappersutredning)

Underlag till `specifikation.md`, avsnitten "Arkitektur", "Steg 0" och "Bygge och utvecklingsmiljö".
Insamlat 2026-12-10 från primärkällor: GitHub-repon (källkod på angivna taggar), Hugging Face-modellkort och HF-API,
registry-API:er för Docker Hub, GHCR och Quay, samt crates.io och static.rust-lang.org.
Det finns ingen NVIDIA-GPU på maskinen där utredningen gjordes, så inget här är provkört.

Märkning:
- **[verifierat]**: läst direkt i källan (fil på en låst tagg/commit eller i ett registry-API).
- **[overifierat]**: slutsats eller konstruktion som inte har körts eller inte går att läsa ut ur källan. Ska provas i Steg 0 på GPU-maskinen.

---

## Sammanfattning av pinnar

| Vad | Pinne | Status |
|---|---|---|
| Unlimited-SVG, HF-revision | `baidu/Unlimited-SVG@b639846504cd82058351bd2db65da17c4a848b6c` (lastModified 2026-12-01) | verifierat |
| Unlimited-SVG, GitHub-repo (README + `infer_vllm.py`) | `baidu/Unlimited-SVG@d6460dc16fc7c1daba989afedf7c86dcb60ce481` (main, 2026-12-08) | verifierat |
| vLLM för `svg-worker` | `vllm==0.33.0` → `vllm/vllm-openai:v0.33.0@sha256:d825baf9ce4b1b6bfc5ecc7b79880c7e6748c65a72d697ce3d47607aafa84c6e` (index; amd64 `sha256:91ee972a…10b3`) | verifierat (taggen finns) |
| Granite Docling V2 500M, HF-revision | `ibm-granite/granite-docling-v2-500m@5c755096c2bda47ca448794fb842f758dd959a58` | verifierat |
| Granite Docling V2 2B, HF-revision | `ibm-granite/granite-docling-v2-2b@1188de9c73d1944d15bbd03ea8691fffe9d1ac09` | verifierat |
| vLLM för `granite-vlm` | `vllm/vllm-openai:v0.35.0@sha256:626d4b152473e627bf5e90e91e4e37a654e9e3701c27926e89acec55a6cc3c56` (första release med Granite Docling) | verifierat att stödet finns i v0.35.0, inte provkört |
| docling-rs-serve (CPU) | `ghcr.io/docling-project/docling-rs-serve:v2.100.1@sha256:841d005249abb312f6b3a2f1d17d01cddec44323ddb8511d9f26152e140cce4c` | verifierat |
| docling-rs-serve (CUDA) | `ghcr.io/docling-project/docling-rs-serve-cuda:v2.100.1` (taggen finns, HTTP 200; digest inte hämtad) | verifierat (tagg) |
| docling-serve (Python, CPU) | `quay.io/docling-project/docling-serve-cpu:v1.41.0@sha256:01150ae379e663bfd8667a499d056f0ec6464fc2952c5ca01f7af58216239453` (låser `docling-slim==2.155.0`, `docling-jobkit==3.10.0` i `uv.lock`) | verifierat |
| Rust | 1.100.1 (stable, 2026-11-25) → `rust:1.100.1-alpine3.24@sha256:18f976945a72e7862f00f6aa3b3c96e4abb0db4316dbb098498b0eb1b936c915` (samma digest som `rust:1.100.1-alpine`) | verifierat |
| cargo-chef | 0.1.78 (crates.io `max_stable_version`) | verifierat |

---

## 1. Unlimited-SVG (`svg-worker`)

Källor:
- https://github.com/baidu/Unlimited-SVG (README, avsnittet "### vLLM", och `infer_vllm.py`)
- https://huggingface.co/baidu/Unlimited-SVG (samma instruktioner i modellkortet)
- https://huggingface.co/api/models/baidu/Unlimited-SVG (`sha`)

### 1.1 Låsta versioner (README, vLLM-vägen) [verifierat]

```bash
uv venv .venv-svg-vllm --python 3.12
uv pip install --python .venv-svg-vllm/bin/python \
  vllm==0.33.0 torch==2.14.0 nvidia-cudnn-cu13==9.24.0.43 \
  openai==3.60.0 pillow==13.0.0
```

- `vllm==0.33.0`. vLLM:s `requirements/cuda.txt` på taggen `v0.33.0` låser också `torch==2.14.0`, så torch i den officiella avbilden matchar. [verifierat]
- `nvidia-cudnn-cu13==9.24.0.43`: README lägger dess `lib`-katalog först i `LD_LIBRARY_PATH`. Om avbilden `v0.33.0` innehåller exakt den cuDNN-versionen har inte kontrollerats. **[overifierat]** Rekommendation: installera `nvidia-cudnn-cu13==9.24.0.43` i `svg-worker`-avbilden och sätt `LD_LIBRARY_PATH` på samma sätt som README gör.
- Modellen: `model_type: deepseek_vl_v2`, arkitekturer `UnlimitedSVGForCausalLM` och `DeepseekOCRForCausalLM`, `custom_code` (kräver `--trust-remote-code`). Licens MIT.

### 1.2 Processor-patchen (exakt kod från README) [verifierat]

```python
import re
import sysconfig
from pathlib import Path

path = Path(sysconfig.get_path("purelib")) / "vllm/transformers_utils/processors/deepseek_ocr.py"
source = path.read_text()
for name, value in {"BASE_SIZE": 2048, "IMAGE_SIZE": 2048, "CROP_MODE": False}.items():
    source, count = re.subn(rf"^{name} = .+$", f"{name} = {value}", source, flags=re.M)
    if count != 1:
        raise RuntimeError(f"Cannot configure {name}")
temporary = path.with_suffix(".py.tmp")
temporary.write_text(source)
temporary.replace(path)
```

Vad som ändras i `vllm/transformers_utils/processors/deepseek_ocr.py` på taggen `v0.33.0` (rad 21–23, ursprungligen läget "Gundam"):

| Konstant | Original v0.33.0 | Efter patch |
|---|---|---|
| `BASE_SIZE` | `1024` | `2048` |
| `IMAGE_SIZE` | `640` | `2048` |
| `CROP_MODE` | `True` | `False` |

`MIN_CROPS = 2` och `MAX_CROPS = 6` lämnas orörda. Varje regex träffar exakt en rad i v0.33.0 (`grep` gav exakt en träff per namn). Skriptet avbryter med fel om antalet träffar inte är 1, vilket uppfyller kravet i specifikationen att "bygget ska fallera om patchen inte går att applicera exakt".

Byggnoteringar **[overifierat, ej provbyggt]**:
- I `vllm/vllm-openai` installeras vLLM med `uv pip install --system` under `/usr/local/lib/python3.12/dist-packages/` (Dockerfile v0.33.0, Ubuntu 24.04, CUDA 13.0.3, Python 3.12). `sysconfig.get_path("purelib")` *bör* peka dit, men det beror på Debians python-schema. Säkrare i Dockerfile: ta fram sökvägen med `python3 -c "import vllm, pathlib; print(pathlib.Path(vllm.__file__).parent)"` och verifiera efteråt med `grep -c '^BASE_SIZE = 2048$'` med flera.
- Avbildens `ENTRYPOINT` är `["vllm", "serve"]` (Dockerfile v0.33.0, steget `vllm-openai`). `command:` i compose börjar därför med modellnamnet.
- Konstanterna används som defaultargument i funktionssignaturer (rad 161, 162, 235, 290). Patchen måste därför ske i filen före import, alltså vid build, vilket stämmer med specifikationen.

### 1.3 Miljövariabler för servern [verifierat]

```bash
VLLM_CUDNN_LIB="$PWD/.venv-svg-vllm/lib/python3.12/site-packages/nvidia/cudnn/lib"
LD_LIBRARY_PATH="$VLLM_CUDNN_LIB${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
CUDA_VISIBLE_DEVICES=0
VLLM_USE_V2_MODEL_RUNNER=0
TRITON_ALLOW_NON_CONSTEXPR_GLOBALS=1
```

I containern blir cuDNN-sökvägen `/usr/local/lib/python3.12/dist-packages/nvidia/cudnn/lib`. **[overifierat]** Lägg till `HF_HUB_OFFLINE=1` efter första nedladdningen (krav i specifikationen).

### 1.4 `vllm serve`, exakt från README [verifierat]

```bash
vllm serve baidu/Unlimited-SVG \
  --served-model-name Unlimited-SVG --trust-remote-code \
  --no-enable-prefix-caching --mm-processor-cache-gb 0 \
  --limit-mm-per-prompt '{"image":1}' --max-model-len 32768 --max-num-seqs 1 \
  --gpu-memory-utilization 0.8 \
  --compilation-config '{"cudagraph_mode":"FULL_DECODE_ONLY","cudagraph_capture_sizes":[1,2,4,8]}' \
  --host 127.0.0.1 --port 10000
```

För compose: `--host 0.0.0.0` (bara på det interna nätet `backend`), `--revision b639846504cd82058351bd2db65da17c4a848b6c`, och ett lägre `--gpu-memory-utilization` om kortet delas med `granite-vlm` (0,8 + 0,8 ryms inte på ett kort; mäts i Steg 0 punkt 2). **[overifierat]**

### 1.5 Klientanrop (från `infer_vllm.py`) [verifierat]

Förbehandling (`docmirror` behöver göra samma sak i Rust):
1. `ImageOps.exif_transpose(image)`.
2. `flatten_alpha`: bilder med alfa (`RGBA`, `LA`, `PA` eller `transparency` i info) läggs mot vit bakgrund `(255,255,255)` med alfakanalen som mask. Annars `convert("RGB")`.
3. `ImageOps.pad(..., (2048, 2048), method=BICUBIC, color=(127,127,127))`: skalar så att bilden ryms och behåller proportionerna, centrerar och fyller ut med grått.
4. PNG, base64, `data:image/png;base64,…`.

Anrop (OpenAI-klient, `base_url=http://127.0.0.1:10000/v1`, `api_key="EMPTY"`, `timeout=6000`):

```json
POST /v1/chat/completions
{
  "model": "Unlimited-SVG",
  "messages": [{"role": "user", "content": [
    {"type": "image_url", "image_url": {"url": "data:image/png;base64,<...>"}},
    {"type": "text", "text": "<image> SVG:"}
  ]}],
  "temperature": 0,
  "top_p": 1,
  "max_tokens": 30000,
  "stream": true,
  "top_k": 0,
  "repetition_penalty": 1
}
```

(`top_k` och `repetition_penalty` skickas som `extra_body`, alltså på toppnivå i JSON.) Ordningen i `content` är bild först, sedan text.

Temperatur enligt README: `0–0.3` för CAD, diagram och grafer, `0.5–0.8` för foton och naturliga scener (för att undvika upprepningsloopar). Specifikationen vill att 0 och 0,3 testas.

### 1.6 Extraktion och validering [verifierat]

```python
match = re.search(r"<svg\b.*?</svg>", raw_text, re.DOTALL)
if match is None:
    raise RuntimeError("Incomplete SVG. See output-vllm.txt.")
svg = match.group()
ElementTree.fromstring(svg)   # måste gå att parsa som XML
```

Det är alltså en lat (non-greedy) matchning av första `<svg …>…</svg>`, där `.` även matchar radbrytningar, följt av en XML-parsning. I Rust motsvaras det av regex `(?s)<svg\b.*?</svg>` plus `quick-xml`-parsning. Specifikationens egna valideringsregler kommer ovanpå.

---

## 2. Granite Docling V2 (`granite-vlm`)

Källor:
- https://huggingface.co/ibm-granite/granite-docling-v2-500m (README på revision `5c755096…`)
- https://huggingface.co/ibm-granite/granite-docling-v2-2b (README på revision `1188de9c…`)
- vLLM PR #66581 "[Model] Add Granite Docling" (sammanslagen 2026-11-24, `8b014b2c…`) och release v0.35.0 (2026-12-08), som listar "IBM Granite Docling (#66581)".
- docling `docling/datamodel/stage_model_specs.py` (v2.157.0)

### 2.1 Versioner

- Modellkortet (båda storlekarna) [verifierat]:
  ```bash
  pip install -U vllm --pre "transformers==5.23.0" \
    --extra-index-url https://wheels.vllm.ai/nightly
  ```
  Kortet innehåller en kommentar: `<!-- RELEASE: once a vLLM release includes Granite Docling, pin that release here instead of the nightly. -->`. Kortet har alltså inte uppdaterats sedan v0.35.0 släpptes.
- **vLLM v0.35.0 innehåller stödet** [verifierat i källan]: `GraniteDoclingForConditionalGeneration` finns i `vllm/model_executor/models/registry.py` på v0.35.0 men inte på v0.34.0. Exemplet `examples/generate/multimodal/granite_docling_density_router_online.py` och flaggan `--trust-request-mm-kwargs` finns också på v0.35.0. Modellen körs via vLLM:s Transformers-backend (`--model-impl transformers`, "No model file"). Docling skriver dessutom: "That backend supports DeepStack only in vLLM versions later than 0.34.0". v0.33.0 (Unlimited-SVG:s version) fungerar alltså **inte** för Granite.
- transformers: v0.35.0 kräver `transformers >= 5.16.1, < 5.26.0` (`requirements/common.txt`). Modellen kräver ≥ 5.23.0 (docling: `min_engine_version="5.23.0"`, Transformers-snabbstarten: `transformers>=5.23.0`, modellkortets vLLM-rad: `==5.23.0`). Vilken transformers-version som faktiskt finns i avbilden `v0.35.0` (byggd 2026-12-08, så troligen 5.25.1) är **[overifierat]**. Kontrollera med `docker run --rm --entrypoint python3 vllm/vllm-openai:v0.35.0 -c "import transformers; print(transformers.__version__)"`. Ligger den under 5.23.0, eller om modellkortet ska följas exakt, lägg ett tunt lager med `pip install transformers==5.23.0`.
- Alternativ: `vllm/vllm-openai:nightly` (2026-12-10: `nightly-a7969e711d0c399ab6e652d833873969d54ad5e4`, index `sha256:3dc0e930…` för amd64). Det är det modellkortet egentligen anger, men nightly kan inte reproduceras; använd i så fall den commit-taggade `nightly-<sha>`. Rekommendation: **v0.35.0**.

### 2.2 `vllm serve` (modellkortet) [verifierat]

500M:
```bash
vllm serve ibm-granite/granite-docling-v2-500m \
  --model-impl transformers \
  --max-model-len 32768 \
  --max-num-batched-tokens 16384 \
  --limit-mm-per-prompt '{"image": 1}' \
  --speculative-config '{"method": "mtp", "num_speculative_tokens": 3}' \
  --api-server-count 8 \
  --gpu-memory-utilization 0.8 \
  --trust-request-mm-kwargs
```

2B (ingen täthetsrouter, alltså varken `--trust-request-mm-kwargs` eller `--gpu-memory-utilization` i kortet):
```bash
vllm serve ibm-granite/granite-docling-v2-2b \
  --model-impl transformers \
  --max-model-len 32768 \
  --max-num-batched-tokens 16384 \
  --limit-mm-per-prompt '{"image": 1}' \
  --speculative-config '{"method": "mtp", "num_speculative_tokens": 3}' \
  --api-server-count 8
```

Anpassning för PoC:n **[overifierat]**: lägg till `--revision <sha>`, `--served-model-name` (behåll gärna repo-id:t, se 3.3), `--host 0.0.0.0` och `--port 8000`. Sänk `--api-server-count` (kortet räknar med cirka 32 CPU-kärnor för 8 processer). Sätt `--gpu-memory-utilization` så att även `svg-worker` får plats. MTP (`--speculative-config`) påverkar enligt kortet bara hastigheten, inte utdata.

### 2.3 Anrop från klient [verifierat]

**Prompten är `<doclang>`, inte "Convert this page to docling."** (den äldre prompten hör till granite-docling-258M och SmolDocling).

```json
POST /v1/chat/completions
{
  "model": "ibm-granite/granite-docling-v2-500m",
  "messages": [{"role": "user", "content": [
    {"type": "image_url", "image_url": {"url": "data:image/png;base64,<...>"}},
    {"type": "text", "text": "<doclang>"}
  ]}],
  "temperature": 0.0,
  "max_tokens": 16384,
  "skip_special_tokens": false,
  "mm_processor_kwargs": {"fine_route": false}
}
```

- `skip_special_tokens: false` är **obligatoriskt**. DocLang-taggar och lägestoken är specialtoken, och utan flaggan blir bara naken text kvar.
- Docling skickar dessutom `"stop": ["</doclang>", "<|end_of_text|>"]` och `"include_stop_str_in_output": true` så att den avslutande `</doclang>` behålls för parsern.
- `mm_processor_kwargs` gäller bara 500M och kräver att servern startats med `--trust-request-mm-kwargs`. Utan fältet går varje sida den grova vägen (64 token per ruta).
- En sida per anrop. Rendera PDF-sidor till bild, till exempel med 144 DPI (kortet) eller med skala 2,0 som i docling-presets.
- Uppgiftsprompter (exakt format: ett mellanslag efter `<doclang>`, uppgifterna separerade med `, `): `<doclang> [<table>]`, `<doclang> [<ocr>, <layout>]`, `<doclang> [<detailed>]` (hela sidan plus bildbeskrivningar). Tillåtna uppgifter: `<ocr>`, `<table>`, `<formula>`, `<picture>`, `<code>`, `<layout>`, `<detailed>`. Modellen följer inga fritextinstruktioner. Om det begärda innehållet saknas blir svaret `<doclang></doclang>`.

### 2.4 Utdataformat [verifierat]

**DocLang** (XML-vokabulär, spec 0.9 på https://doclang.ai/), efterföljaren till DocTags. Varje element består av sin typ, fyra lägestoken (`x0 y0 x1 y1` på ett rutnät 512×512 med origo uppe till vänster) och sitt innehåll. Tabeller kodas med OTSL (`<ched/>`, `<fcel/>`, `<nl/>`, …) och formler som LaTeX. Utdata konverteras förlustfritt till `DoclingDocument` med `docling_core.transforms.deserializer.doclang.DocLangDocDeserializer().deserialize_str(...)` och därifrån till Markdown, HTML eller JSON. Båda Docling-backendarna gör den här konverteringen själva.

### 2.5 Täthetsroutern ("density router") [verifierat]

- Finns bara i **500M** (0,1M parametrar; `config.json`: `density_router_threshold: 0.4`, `density_router_hidden_size: 128`). Den läser vision-encoderns features och väljer mellan grov väg (64 token per ruta) och fin väg (256 token per ruta) för täta sidor, som tidningar och liten CJK-text. På OmniDocBench skickades 26 % av sidorna den fina vägen.
- Routern **kan inte köras i vLLM-servern** (den behöver vision-features innan promptlängden ligger fast). Klienten kör den, alltså en egen GPU-process med transformers (`model.model.predict_fine_route(pixel_values, pixel_attention_mask)`), och skickar `mm_processor_kwargs: {"fine_route": true|false}` per anrop. `--gpu-memory-utilization 0.8` på 500M-servern lämnar plats åt routern på samma kort.
- Följd för PoC:n: `docmirror` är `FROM scratch` utan ML och kan inte köra routern. Varken docling-rs-serve eller docling-serve (API-motorn) kör den heller (docling kör `fine_route="auto"` bara med inline-motorerna Transformers och MLX). Med vår arkitektur går **alla sidor den grova vägen** om vi inte bygger något extra. Det sänker sannolikt kvaliteten på täta sidor. Ett alternativ är att tvinga `fine_route: true` globalt (bara för 500M, via `DOCLING_RS_VLM_EXTRA_BODY`, se 3.2), vilket kostar fyra gånger fler vision-token. **[overifierat, beslut krävs]**
- 2B saknar fin väg ("the 2B model has no fine path", docling).

### 2.6 Språk [verifierat]

Modellkortets `language:` listar en, zh, ja, ko, ar, de, es, fr, it, nl, pl och pt. **Svenska finns inte med.** Steg 0 punkt 6 kvarstår.

---

## 3. docling.rs / docling-rs-serve

Källor: https://github.com/docling-project/docling.rs, taggen `v2.100.1` (2026-12-05): `crates/docling/src/vlm.rs`, `crates/docling-serve/README.md`, `crates/docling-serve/src/compat.rs`, `docs/OPTIONS.md`, `docs/DEPLOYMENT.md`, `docs/env-vars.csv`.

### 3.1 API (kort)

- Egen väg: `POST /v1/convert` (multipart-fält `file`, eller JSON). Alternativ skickas som query, multipart-fält eller JSON-nycklar. `to=md|json|html|text|dclx|…`, `images=placeholder|embedded`.
- Kompatibel väg med Python docling-serve: `POST /v1/convert/file` (multipart-fält `files`), `POST /v1/convert/source` och varianter med `/async`. Svarsform: `{"document": {"filename", "md_content", "json_content", "html_content", "text_content", "doctags_content", "doclang_content"}, "status", "errors", "processing_time", "timings"}`. `doctags_content` är alltid `null`.
- `image_export_mode`: `embedded` (standard), `placeholder`. **`referenced` accepteras men behandlas som `placeholder`** (compat.rs: "there is no such place in a response body"). Bildbytes får man alltså bara som `embedded` (data-URI:er i Markdown, eller `image.uri` i JSON).
- Okända alternativ, bland annat `vlm_pipeline_preset`, `pdf_backend`, `table_mode` och preset-reglage för bildbeskrivning, **accepteras och ignoreras**.
- Prober: `GET /health`, `GET /ready` (503 tills `--warmup` är klar), `GET /metrics`, `GET /v1/config`. Standardadress `127.0.0.1:5001`, så i container krävs `--addr 0.0.0.0:5001` **[overifierat: kontrollera om avbildens CMD redan sätter det]**.

### 3.2 Extern VLM-endpoint (pipeline `vlm`) [verifierat]

| Mekanism | Namn |
|---|---|
| Fält i anropet | `pipeline=vlm`, `vlm_endpoint`, `vlm_model`, `vlm_api_key`, `vlm_prompt`, `vlm_max_tokens` (standard 8192) |
| Miljövariabler (reservvärden på servern) | `DOCLING_RS_VLM_ENDPOINT`, `DOCLING_RS_VLM_MODEL`, `DOCLING_RS_VLM_API_KEY`, `DOCLING_RS_VLM_PROMPT`, `DOCLING_RS_VLM_TIMEOUT` (sekunder, standard 600), `DOCLING_RS_VLM_EXTRA_BODY` (JSON-objekt som slås ihop med varje anrop på toppnivå), `DOCLING_RS_VLM_DEBUG` |
| CLI | `--pipeline vlm --vlm-endpoint … --vlm-model … --vlm-api-key … --vlm-prompt … --vlm-max-tokens …` |
| Serverpolicy | `--allowed-pipelines standard,vlm` / `--default-pipeline standard` (eller `DOCLING_SERVE_ALLOWED_PIPELINES` / `DOCLING_SERVE_DEFAULT_PIPELINE`). Om anropet själv anger `vlm_endpoint` krävs `--allow-url-fetch`, och privata IP-adresser blockeras då om inte `DOCLING_RS_ALLOW_PRIVATE_IP_FETCH=1`. **Sätt därför endpointen med miljövariabel på servern**, inte i anropet. |

- `vlm_endpoint` tar antingen `/v1`-basen eller hela URL:en till `…/chat/completions`.
- Miljövariablerna slår **inte** på VLM-vägen. Anropet måste fortfarande ange `pipeline=vlm`.
- Om modellnamnet innehåller `granite-docling-v2` (versaler och gemener spelar ingen roll, `_` räknas som `-`) skickar docling.rs automatiskt prompten `<doclang>`, `skip_special_tokens: false`, `stop: ["</doclang>", "<|end_of_text|>"]` och `include_stop_str_in_output: true`, med `temperature: 0`. Ordningen i `content` är **text först, sedan bild**. **Därför ska `--served-model-name` i `granite-vlm` innehålla `granite-docling-v2`** (till exempel repo-id:t), annars faller den tillbaka på prompten "Convert this page to docling.".
- `fine_route` skickas inte. Vill man ha fin väg för alla sidor: `DOCLING_RS_VLM_EXTRA_BODY='{"mm_processor_kwargs":{"fine_route":true}}'` och `--trust-request-mm-kwargs` på vLLM-servern. **[overifierat]**
- En sida som misslyckas eller kapas (`finish_reason=length`) ger `partial_success` (huvudet `X-Docling-Status`). PDF-sidor renderas med pdfium i skala 2,0. En fristående bild skickas som den är.

Exempel (CPU-avbild, VLM via `granite-vlm`) **[overifierat]**:
```yaml
docling:
  image: ghcr.io/docling-project/docling-rs-serve:v2.100.1@sha256:841d005249abb312f6b3a2f1d17d01cddec44323ddb8511d9f26152e140cce4c
  environment:
    DOCLING_RS_VLM_ENDPOINT: http://granite-vlm:8000/v1
    DOCLING_RS_VLM_MODEL: ibm-granite/granite-docling-v2-500m
    DOCLING_RS_VLM_TIMEOUT: "600"
```
```bash
curl -F files=@scan.pdf -F pipeline=vlm -F to_formats=md -F to_formats=json \
     -F image_export_mode=embedded http://docling:5001/v1/convert/file
```

### 3.3 Bildklassificering och bildbeskrivning [verifierat]

- `do_picture_classification` (CLI `--enrich-picture-classes`): DocumentFigureClassifier-v2.5 (ONNX, cirka 17 MB) med 26 klasser: `logo, photograph, icon, engineering_drawing, line_chart, bar_chart, other, table, flow_chart, screenshot_from_computer, signature, screenshot_from_manual, geographical_map, pie_chart, page_thumbnail, stamp, music, calendar, qr_code, bar_code, full_page_image, scatter_plot, chemistry_structure, topographical_map, crossword_puzzle, box_plot`. Resultatet hamnar i JSON som `classification`-annotation och `meta.classification`, medan Markdown inte påverkas. Modellen hämtas som standard in i avbilden (`.models/picture_classifier.onnx`, kan överstyras med `DOCLING_PICTURE_CLASSIFIER_ONNX`). Saknas modellen varnar den en gång och hoppar över klassificeringen.
- `do_picture_description` plus `picture_description_endpoint`, `_model`, `_api_key`, `_prompt`, `_mode` (`caption`|`ocr`) och `_concurrency`. Faller tillbaka på `vlm_*` och sedan `DOCLING_RS_VLM_*` (men inte på prompten). På den kompatibla vägen accepteras även docling-serves `picture_description_api` (JSON med `url`, `params.model`, `headers`, `prompt`, `concurrency`). `picture_description_local` ignoreras.
- `do_picture_ocr`, `picture_ocr_classes` (urval via klassificeraren) och `picture_ocr_min_side` (standard 32 px).
- **[overifierat]** Om klassificeringen körs även när `pipeline=vlm` har inte kontrollerats. I VLM-vägen kommer bilderna från DocLang-bboxar.

---

## 4. Python docling-serve (profilen `docling-py`)

Källor: https://github.com/docling-project/docling-serve, taggen `v1.41.0` (`docs/usage.md`, `docs/configuration.md`, `README.md`, `uv.lock`); docling `v2.157.0`/`2.155.0` (`stage_model_specs.py`, `vlm_engine_options.py`); docling-jobkit `v3.10.0` (`convert/manager.py`).

### 4.1 `POST /v1/convert/file` [verifierat]

Multipart (`multipart/form-data`). Fältet för filer heter **`files`** och kan upprepas. Listor skickas som upprepade fält (`-F to_formats=md -F to_formats=json`).

Relevanta fält (`ConvertDocumentsOptions`):
- `from_formats`: `pdf`, `docx`, `pptx`, `xlsx`, `html`, `image`, `md`, `csv`, …
- `to_formats`: `md`, `json`, `yaml`, `html`, `html_split_page`, `text`, `doctags`, `vtt`, `doclang`, `dclx`, `chunks`, `latex` (standard `md`).
- `image_export_mode`: `placeholder` (**standard**), `embedded`, `referenced`.
- `do_ocr` (standard true), `force_ocr`, `ocr_lang` (lista med BCP-47-taggar, till exempel `sv`), `ocr_preset`, `ocr_engine` (föråldrat).
- `pipeline`: `standard` | `vlm` (standardvärdet styrs av `DOCLING_SERVE_DEFAULT_PIPELINE`).
- `vlm_pipeline_preset` (till exempel `default`, `granite_docling_v2_500m`, `granite_docling_v2_2b`) och `vlm_pipeline_custom_config` (kräver `DOCLING_SERVE_ALLOW_CUSTOM_VLM_CONFIG=true`). `vlm_pipeline_model`, `vlm_pipeline_model_api` och `vlm_pipeline_model_local` är föråldrade.
- `include_images` (standard true), `images_scale` (2,0), `page_range`, `document_timeout`, `do_table_structure`, `table_mode`, `pdf_backend`, `md_page_break_placeholder`.
- `do_picture_classification`, `picture_classification_preset`, `do_picture_description`, `picture_description_preset`, `picture_description_custom_config`, `picture_description_area_threshold`, `picture_description_api` (föråldrat).

Svar (ett dokument):
```jsonc
{
  "document": {"filename": "...", "md_content": "", "json_content": {}, "html_content": "",
               "text_content": "", "doctags_content": "", "doclang_content": ""},
  "status": "success|partial_success|skipped|failure",
  "processing_time": 0.0, "timings": {}, "errors": []
}
```
(`doclang_content` finns i jobkit `results.py`. Flera dokument eller `target` av typen zip ger en zip-fil.) Synkrona anrop väntar högst `DOCLING_SERVE_MAX_SYNC_WAIT` sekunder (standard 120). Använd `/v1/convert/file/async` för långa jobb.

### 4.2 Avbild [verifierat]

`quay.io/docling-project/docling-serve-cpu:v1.41.0@sha256:01150ae379e663bfd8667a499d056f0ec6464fc2952c5ca01f7af58216239453` (manifestlista, 4 underordnade). Speglas på `ghcr.io/docling-project/docling-serve-cpu`. CUDA-varianter: `-cu128`, `-cu130`. `uv.lock` i v1.41.0 låser `docling-slim 2.155.0` och `docling-jobkit 3.10.0`.

### 4.3 Preset-namn [verifierat]

- **`granite_docling_v2_500m`** och **`granite_docling_v2_2b`** (docling `stage_model_specs.py`; namnen finns också i `docling/cli/models.py`). `DOCLING_SERVE_DEFAULT_VLM_PRESET` har standardvärdet `granite_docling_v2_500m`.
- Presets: prompt `<doclang>`, `response_format=doclang`, `scale=2.0`, `stop_strings ["</doclang>", "<|end_of_text|>"]`, `max_new_tokens` 8192 (500M) respektive 16384 (2B), API-timeout 90 s respektive 180 s, `concurrency=4`, och API-parametrarna `skip_special_tokens: false` och `include_stop_str_in_output: true`. `default_engine_type=AUTO_INLINE`, alltså att köra lokalt i processen. **Den inbyggda preseten pratar därför inte med en extern vLLM.**
- `granite_docling` (utan v2) är den gamla 258M-modellen. Den ska inte användas.

### 4.4 Peka docling-serve mot `granite-vlm`

Obligatoriskt: `DOCLING_SERVE_ENABLE_REMOTE_SERVICES=true` [verifierat]. Två vägar:

**A. Admin-preset (rekommenderad)** via `DOCLING_SERVE_CUSTOM_VLM_PRESETS`. Värdet är ett JSON-objekt där preset-id mappas mot ett komplett `VlmConvertOptions`, alltså **både `model_spec` och `engine_options` krävs** (jobkit validerar med `VlmConvertOptions.model_validate`, och `engine_options.engine_type` avgör klassen). Konstruerat utifrån schemat **[overifierat, inte provkört]**:

```bash
DOCLING_SERVE_ENABLE_REMOTE_SERVICES=true
DOCLING_SERVE_DEFAULT_VLM_PRESET=gd2_500m_remote
DOCLING_SERVE_ALLOWED_VLM_PRESETS='["gd2_500m_remote","gd2_2b_remote"]'
DOCLING_SERVE_CUSTOM_VLM_PRESETS='{
  "gd2_500m_remote": {
    "model_spec": {
      "name": "Granite-Docling-v2-500M",
      "default_repo_id": "ibm-granite/granite-docling-v2-500m",
      "revision": "5c755096c2bda47ca448794fb842f758dd959a58",
      "prompt": "<doclang>",
      "response_format": "doclang",
      "stop_strings": ["</doclang>", "<|end_of_text|>"],
      "max_new_tokens": 8192
    },
    "engine_options": {
      "engine_type": "api",
      "url": "http://granite-vlm:8000/v1/chat/completions",
      "params": {"model": "ibm-granite/granite-docling-v2-500m",
                 "skip_special_tokens": false,
                 "include_stop_str_in_output": true},
      "timeout": 90,
      "concurrency": 4
    },
    "scale": 2.0
  }
}'
```
OBS: när `params` sätts av användaren ignoreras modellspecens API-standardvärden (`if not self.user_params`). Därför måste `skip_special_tokens` och `include_stop_str_in_output` stå i `params` som ovan. `engine_type`-värden: `api`, `api_openai`, `api_ollama`, `api_lmstudio`, `vllm`, `transformers`, `mlx`, `auto_inline`.

**B. Konfiguration per anrop**: `DOCLING_SERVE_ALLOW_CUSTOM_VLM_CONFIG=true` och `vlm_pipeline_custom_config` med samma objekt i anropet. Det är sämre ur säkerhetssynpunkt.

Anrop:
```bash
curl -F files=@scan.pdf -F pipeline=vlm -F vlm_pipeline_preset=default \
     -F to_formats=md -F to_formats=json -F image_export_mode=embedded \
     http://docling:5001/v1/convert/file
```

Bildklassificering: `do_picture_classification=true` (DocumentFigureClassifier, lokalt). Bildbeskrivning mot extern endpoint: `picture_description_custom_config` med `engine_options.engine_type=api` (kräver `DOCLING_SERVE_ALLOW_CUSTOM_PICTURE_DESCRIPTION_CONFIG=true`) eller en admin-preset via `DOCLING_SERVE_CUSTOM_PICTURE_DESCRIPTION_PRESETS`. Ingår inte i PoC:ns krav.

---

## 5. Rust-byggavbild [verifierat]

- Senaste stabila Rust: **1.100.1** (`channel-rust-stable.toml`: `1.100.1 (20ddd0171 2026-11-25)`).
- Docker Hub: `rust:1.100.1-alpine3.24@sha256:18f976945a72e7862f00f6aa3b3c96e4abb0db4316dbb098498b0eb1b936c915`, samma digest som `rust:1.100.1-alpine` och `rust:1.100-alpine` (uppdaterad 2026-12-01). Lås Alpine-versionen explicit (`-alpine3.24`) så att den inte byts när `-alpine` flyttas.
- cargo-chef: **0.1.78** → `cargo install cargo-chef --version 0.1.78 --locked`.
- docling.rs själv bygger med cargo-chef (Dockerfile, utom s390x), vilket bekräftar att mönstret fungerar i praktiken.

---

## 6. Konsekvenser för specifikationen (förslag, inte ändrade)

1. `svg-worker` och `granite-vlm` får **olika** vLLM-versioner (0.33.0 respektive ≥ 0.35.0). Två avbilder på cirka 10 GB vardera. Tabellen i "Containrar" stämmer med det.
2. Specifikationens antagande om prompten för Granite (via Docling) stämmer: `<doclang>`. Prompten "Convert this page to docling." gäller bara äldre modeller.
3. `docling-rs-serve` stöder inte `image_export_mode=referenced`. Använd `embedded` och avkoda data-URI:erna i `docmirror`.
4. Täthetsroutern för 500M går inte att använda utan en extra ML-komponent. Beslut behövs (grov väg alltid, fin väg alltid, eller 2B).
5. `--gpu-memory-utilization` 0,8 + 0,8 går inte ihop på ett kort. Det mäts i Steg 0 punkt 2.
6. Svenska finns inte i modellkortets språklista.
