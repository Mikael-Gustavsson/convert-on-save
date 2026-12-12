# Uppdrag: PoC – spegla en katalogstruktur till Markdown + SVG (containerbaserad)

> Allt körs i containrar via `docker-compose`/`podman-compose`, orkestreringen skrivs i Rust,
> Docling körs som utbytbar tjänst, bilder samlas i en central `_assets/`-katalog med slumpade
> ID:n och en JSONL-nyckel-värdetabell i målträdets rot.

Du ska sätta upp ett nytt projekt för en proof of concept. Börja med att läsa hela uppdraget, verifiera förutsättningarna (se "Steg 0"), skriv sedan `AGENTS.md` och därefter koden. Fråga mig innan du fattar beslut som avviker från det som står här.

## Syfte

Bakgrunden finns i `omvarldsanalys-ai-first-dokumentlager.md`. Ett projekt ska kunna hitta allt det har producerat genom att en LLM söker i ett Markdown-bibliotek med standardverktyg (`rg`, `grep`, `find`, `cat`), **utan vektordatabas och utan RAG**. Det här verktyget bygger det biblioteket.

Det ger två krav som går före allt annat i specen:

1. **Sökbarhet med standardverktyg.** Allt innehåll som går att uttrycka som text ska hamna som ren, sökbar text i `.md`-filer: även text i bilder, tabeller och diagram.
2. **Spårbarhet till originalet.** Varje sökträff ska kunna härledas till originalfilen, och helst till sida, bild eller blad, så att LLM:en kan citera källan och användaren kan öppna den. Se avsnittet "Spårbarhet till originalet".

## Mål

En containerbaserad tjänst, `docmirror`, som:

1. Crawlar en källsökväg rekursivt (monterad skrivskyddat, angiven som sökväg eller `file://`-URL).
2. Skapar ett Markdown-dokument för **varje** fil i källträdet, i en speglad katalogstruktur, med källhänvisning i själva filen.
3. Konverterar rasterbilder som är diagram, ritningar o.d. (fristående och inbäddade i dokument) till SVG med [baidu/Unlimited-SVG](https://github.com/baidu/Unlimited-SVG). Övriga bilder (foton) behålls i det rasterformat de har. Bildens text läggs som sökbar text i Markdown-filen.
4. Lägger alla bilder i en central `_assets/`-katalog med slumpade, kollisionsfria namn och för en nyckel-värdetabell (`_index.jsonl`) i målträdets rot.

Källträdet är skrivskyddat och får aldrig ändras. Ingenting installeras på värdmaskinen utöver en container-runtime: inte heller för bygge, test, lint eller utveckling (se "Bygge och utvecklingsmiljö").

I PoC:n körs `docmirror` som ett batchjobb (t.ex. nattligt via en timer på värden), i linje med pilotförslaget i omvärldsanalysen. Realtidstriggers (inotify) ligger utanför PoC:n.

## Arkitektur

### Containrar

All körning sker via en `compose.yaml` som kombinerar små, atomära containrar med var sitt ansvar. Egna avbilder ska vara så nära `FROM scratch` som möjligt; tredjepartsavbilder används som de är, med fast version (tagg + digest).

| Tjänst | Ansvar | Avbild | GPU |
|---|---|---|---|
| `docmirror` | Crawling, routing, hashning, anrop till övriga tjänster, SVG-validering, skrivning av resultat, index, journal, loggar, utvärdering | Egen. Rust, statiskt länkad (`x86_64-unknown-linux-musl`), **`FROM scratch`**, numerisk icke-root-`USER` | Nej |
| `docling` | Dokumentkonvertering (native och VLM-väg), bildextraktion, ev. bildklassificering | `ghcr.io/docling-project/docling-rs-serve` (Rust-port). Alternativ profil: `quay.io/docling-project/docling-serve` (Python) | Valfritt (`-cuda`) |
| `granite-vlm` | Granite Docling V2 bakom OpenAI-kompatibelt API | `vllm/vllm-openai` (version enligt modellkortet) | Ja |
| `svg-worker` | Unlimited-SVG bakom OpenAI-kompatibelt API | Egen, tunn: baserad på `vllm/vllm-openai` i den version Unlimited-SVG låser, med processor-patchen applicerad **vid build** | Ja |

Principer:

- `docmirror` pratar **endast HTTP** med övriga tjänster. Den länkar inte in Docling, ONNX Runtime eller någon ML-runtime. Därför kan den vara `FROM scratch`.
- Docling-backenden är utbytbar via konfiguration (`docling.backend = "rs" | "py"`). Gränssnittet mot Docling kapslas i en adapter i `docmirror` så att skillnader i API mellan `docling-rs-serve` och `docling-serve` hanteras på ett ställe.
- `svg-worker` behöver ingen egen wrapperkod: vLLM exponerar redan ett OpenAI-kompatibelt API. Prompt (`<image> SVG:`), temperatur, `max_tokens`, extraktion av `<svg>…</svg>` och validering sköts av `docmirror`.
- Patchen av vLLM:s DeepSeek-OCR-processor (som Unlimited-SVG kräver) är **godkänd** så länge den sker i `svg-worker`-avbildens `Dockerfile`, är versionslåst och dokumenterad. Den får aldrig ske i någon annan container eller vid körning.
- Modellvikter lagras i en namngiven volym (`models`) som delas av `granite-vlm` och `svg-worker`. Efter första nedladdningen körs modelltjänsterna med `HF_HUB_OFFLINE=1`.

### Nätverk och volymer

```
networks:
  backend:   internal: true      # docmirror ↔ docling ↔ granite-vlm ↔ svg-worker, ingen utgående trafik
  egress:                        # endast för modellnedladdning (profil "fetch-models")

volumes / mounts i docmirror:
  /src    ← källträdet, :ro      (bind-mount, eller namngiven volym med cifs/nfs-driver)
  /dst    ← målträdet            (bind-mount eller volym)
  /state  ← journal, loggar, rapporter, cache (namngiven volym, aldrig inuti /dst)
```

- `SRC` kan anges som sökväg (`/src/avtal`) eller `file://`-URL (`file:///src/avtal`); båda ska peka inom en monterad volym. Andra URL-scheman avvisas.
- Två GPU-tjänster kan dela ett kort: `--gpu-memory-utilization` sätts per tjänst i `compose.yaml` så att summan ryms (verifieras i Steg 0).
- Compose-profiler:
  - `gpu` (standard för full körning): alla fyra tjänster.
  - `cpu`: `docmirror` + `docling` (CPU), ingen VLM, ingen SVG (`--no-svg`, `--no-vlm` implicit).
  - `docling-py`: Python-`docling-serve` i stället för Rust-porten.
  - `fetch-models`: engångsjobb som laddar ner vikter till `models`-volymen.
- Hälsokontroller (`healthcheck`) på alla tjänster; `docmirror` startar med `depends_on: condition: service_healthy`. Eftersom `docmirror` är `FROM scratch` (inget skal, ingen curl) implementeras dess egen hälsokontroll som underkommando: `docmirror healthcheck`.

### Dataflöde

```
crawl /src ─► router ─► docling (native | VLM via granite-vlm)
                │              │
                │              └─► Markdown + extraherade bilder
                ├─► fristående bild ─► docling (OCR/VLM-text) + bildflöde
                └─► okänt format ─► unsupported
bildflöde: storlekströskel ─► klassificering ─► dedup (bild-SHA-256 mot index)
          ─► svg-worker (diagram/ritning) ─► validering ─► _assets/*.svg
                                           └─ foto, eller misslyckad SVG ─► originalraster ─► _assets/*.<ext>
skrivning: .md (atomiskt) ─► journal (/state) ─► _index.jsonl (atomisk snapshot)
```

## Teknikval

- **Rust** (stabil, senaste versionen vid projektstart, låst i byggavbilden), `cargo`, `rustfmt`, `clippy -D warnings`, `cargo test`. Verktygskedjan finns bara i containrar, aldrig på värden.
- Riktlinjer för beroenden i `docmirror` (motivera avvikelser): `tokio`, `reqwest` (endast `rustls`, inga OpenSSL-beroenden), `clap`, `serde`/`serde_json`, `toml`, `sha2`, `quick-xml` (SVG-validering), `image` (dimensioner, avkodning, första bildruta), `unicode-normalization`, `getrandom`/`rand` (ID:n), `tracing`, `resvg` (rendering för utvärdering). YAML-frontmatter skrivs utan YAML-bibliotek (enkel, kontrollerad serialisering) eller med ett underhållet bibliotek; inte det arkiverade `serde_yaml`.
- **Docling** via `docling-rs-serve` eller `docling-serve`:
  - Office-format (DOCX, PPTX, XLSX), HTML, Markdown, CSV och PDF med textlager konverteras med native-backends, utan VLM.
  - Skannade PDF:er, PDF:er med svår layout och bilder som innehåller text går via VLM-vägen med **Granite Docling V2** i `granite-vlm` (`ibm-granite/granite-docling-v2-500m` som standard, `ibm-granite/granite-docling-v2-2b` som valbart alternativ).
  - Modellen ger DocLang, som Docling exporterar till Markdown.
- **Unlimited-SVG** i `svg-worker` konverterar raster till SVG.

## Steg 0 – verifiera innan du bygger

Rapportera kort till mig innan du fortsätter:

1. **GPU i containrar:** finns en NVIDIA-GPU med BF16-stöd, och syns den inifrån en container (`podman run --device nvidia.com/gpu=all … nvidia-smi` eller motsvarande i Docker)? På Windows: verifiera NVIDIA Container Toolkit/CDI i WSL2/podman machine. Mät också läshastighet från bind-mount av `SRC` (Windows-diskar via WSL kan vara långsamma).
2. **VRAM:** ryms `granite-vlm` (500M, och separat 2B) och `svg-worker` samtidigt på kortet? Ange vilka `--gpu-memory-utilization`-värden som fungerar.
3. **Docling-backend:** vilket API exponerar `docling-rs-serve` (endpoints, request/response, bildexport som `referenced`/`embedded`, VLM-konfiguration mot extern endpoint, bildklassificering)? Hur skiljer det sig från `docling-serve`? Ange den version som pinnas.
4. **Granite Docling V2:** hur den körs i vLLM (modellkortet anger nightly-vLLM och `transformers==5.23.0`) och hur Docling-backenden konfigureras mot den. Ta reda på exakt preset-/modellnamn för både 500M och 2B. Anta inte att presets för `granite-docling-258M` fungerar.
5. **Unlimited-SVG:** att `svg-worker`-avbilden byggs med patchen och svarar korrekt på en testbild via `chat.completions`, med temperatur 0 och 0,3.
6. **Svenska:** testa Granite Docling V2 (och native-vägen) på ett svenskt dokument med å, ä, ö, både textlager och skannat. Svenska finns inte uttryckligen bland de språk modellkortet nämner; rapportera resultatet.

## Utdatastruktur

Givet källa `SRC` och mål `DST`:

```
SRC/
  avtal/
    avtal-2024.pdf
    bilaga.docx
  bilder/
    karta.png
  data/
    budget.xlsx

DST/
  _index.jsonl
  _assets/
    3f/
      3fq7k2m9x4hd8nwr1c6vbt0yza.svg
    k8/
      k8d2p0s7wn3xe5hg9r1fqv4cmb.svg
    w2/
      w2h9c4r7m1x0kq5ndz8vbt3sfa.jpg     (foto, originalformat)
    ...
  avtal/
    avtal-2024.pdf.md
    bilaga.docx.md
  bilder/
    karta.png.md
  data/
    budget.xlsx.md
```

### Regler

- Markdown-filen heter `<originalnamn inkl. filändelse>.md`. Det undviker kollisioner när `rapport.pdf` och `rapport.docx` ligger i samma katalog.
- Det speglade trädet innehåller **inga** asset-kataloger. Alla bilder ligger i `DST/_assets/<två första tecknen>/<id>.<ext>`, där `<ext>` är `svg` för vektoriserade bilder och annars rasterbildens faktiska format (bestäms från innehållet, inte från källans filändelse).
- Bilder refereras från Markdown med **relativa** länkar, t.ex. från `avtal/avtal-2024.pdf.md`: `![Figur 1](../_assets/3f/3fq7k2m9x4hd8nwr1c6vbt0yza.svg)`.
- En fristående rasterbild (`karta.png`) ger en `.md`-fil som visar SVG:n (eller, för foton, rasterbilden i `_assets/`) och, om bilden innehåller text, även den text som Docling har extraherat.
- **Reserverade namn** i `DST`-roten: `_index.jsonl` och `_assets/`. Om `SRC`-roten innehåller en post med något av dessa namn avbryts körningen innan något skrivs, med ett tydligt felmeddelande. (Längre ner i trädet är namnen inte reserverade, eftersom de inte krockar.)
- **Filnamnsnormalisering:** sökvägar i `DST` och i indexet normaliseras till Unicode NFC. Om två källfiler ger samma målsökväg efter NFC-normalisering, eller efter skiftlägesfri jämförelse (styrs av `case_insensitive_target`, standard `true`), får den andra (i sorterad ordning) suffixet `~<6 första tecknen i dokumentets id>` före `.md`. Kollisionen loggas och syns i indexet.
- Varje `.md` inleds med YAML-frontmatter: dokument-id, `source_path` (relativ till `SRC`, som den faktiskt heter på disk), `source_url` (se "Spårbarhet till originalet"), filtyp, antal sidor/bilder/blad där det är relevant, källfilens storlek, mtime och SHA-256, konverteringsväg (`native`/`vlm`), Docling-backend, modell- och verktygsversioner, tidsstämpel, status (`ok` / `partial` / `unsupported` / `failed`) och listan av asset-id:n i dokumentordning.
- Direkt efter frontmatter kommer en källrad i klartext, se "Spårbarhet till originalet".
- Filer som inte kan konverteras (t.ex. zip, binärer, okända format) får ändå en `.md` med frontmatter, källrad och en rad som förklarar varför innehållet saknas. Därmed går även de att hitta via sökväg och filnamn.

## Spårbarhet till originalet

Grundprincipen: **en sökträff i `DST` ska kunna härledas till originalet med standardverktyg, utan att man först måste slå upp i `_index.jsonl`.** Spårbarheten finns därför i första hand i det speglade trädet; indexet är en maskinläsbar spegel av samma uppgifter och används för omvänd uppslagning från assets och för verktyg.

### Källhänvisning i varje `.md`

- `source_url` är originalets adress **så som användaren når den**, inte containerns `/src`-sökväg. Den byggs från konfigurationen `source_url_base`, t.ex. `file://filserver.example/projekt/`, en UNC-sökväg `\\filserver\projekt\` eller en `https://`-adress (för Gitea senare). Om `source_url_base` saknas används `source_path` och en varning loggas.
- Direkt efter frontmatter står en källrad i klartext, så att den syns även för den som läser filen utan att tolka YAML:
  `> Källa: [avtal-2024.pdf](<source_url>) · PDF · 12 sidor · ändrad 2026-11-02 · konverterad 2026-12-10`
- Länkar i källraden URL-kodas korrekt (mellanslag, å, ä, ö).

### Lägesmarkörer i innehållet

För att en träff ska kunna citeras med sida, bild eller blad infogas markörer i Markdown, alltid på en egen rad och i ett fast, dokumenterat format som en skill kan tolka:

```
<!-- docmirror:loc page=3 -->
<!-- docmirror:loc slide=7 -->
<!-- docmirror:loc sheet="Budget 2025" -->
<!-- docmirror:loc part="bilaga.pdf" -->      (bilagor i mejl, när det stöds)
```

- PDF, skannade dokument och flersidig TIFF: `page=`. PPTX: `slide=`. XLSX: `sheet=`. DOCX och HTML saknar stabila sidor och får inga sidmarkörer; där räcker rubrikstrukturen.
- Positionen hämtas från Doclings provenance-information per element. Om den saknas för ett element ärver det föregående markör.
- Regel för konsumenten (skrivs in i `AGENTS.md` och i den framtida sökskillen): läget för en träff på rad *n* är den närmaste markören ovanför rad *n*.

### Bilder och bildtext

- Varje bildlänk i Markdown följs av bildens text, om Docling/VLM har extraherat någon, som vanlig sökbar text i ett avgränsat block:
  ```
  ![Figur 3: Organisationsschema](../_assets/3f/3fq7k2m9x4hd8nwr1c6vbt0yza.svg)
  <!-- docmirror:image-text 3fq7k2m9x4hd8nwr1c6vbt0yza -->
  Styrgrupp · Projektledare · Arbetsgrupp IT · Arbetsgrupp Juridik
  <!-- /docmirror:image-text -->
  ```
  Därmed hamnar träffar på text i bilder i samma `.md` som källhänvisningen.
- Varje SVG får ett `<metadata>`-element med sitt asset-id och `docmirror`-version. Källa skrivs **inte** in i SVG:n, eftersom en asset kan delas av flera dokument (deduplicering). Rasterbilder lämnas byte för byte orörda.
- Omvänd uppslagning från en asset (t.ex. en träff i en SVG) sker med standardverktyg via asset-id:t, som också är filnamnet: `rg -l <id> --glob '*.md' DST` ger de dokument som använder bilden, och `rg <id> DST/_index.jsonl` ger motsvarande poster i indexet.

### Text som går att söka i

Utdata normaliseras så att `rg` hittar det man förväntar sig:

- Unicode NFC i både sökvägar och innehåll; typografiska ligaturer (t.ex. `ﬁ`) expanderas; mjuka bindestreck (U+00AD) och nollbreddstecken tas bort.
- Ett stycke per rad, ingen hård radbrytning inne i stycken. Avstavning över radbrytning från PDF slås ihop där det kan avgöras säkert (t.ex. `doku-` + `ment`).
- Tabeller skrivs som Markdown-tabeller; celler som innehåller radbrytningar slås ihop till en rad.
- Normaliseringen kan stängas av per regel i konfigurationen, och påverkar aldrig `source_path`/`source_url`, som ska visa originalets namn exakt.

### `_index.jsonl` – nyckel-värdetabell

En JSON-post per rad. Varje post har ett unikt `key` och ett `type`. Filen är målträdets publicerade innehållsförteckning och är **den enda sanningskällan** för vad som är publicerat; den ersätter det separata hash-manifestet i v1.

**ID:n:** 128 slumpbitar från ett kryptografiskt säkert slumptal, kodade som 26 tecken gemen base32 (Crockford, utan `i l o u`). Ett ID tilldelas en gång och återanvänds så länge posten finns; det härleds aldrig från sökväg eller innehåll. Det gör namnen kollisionsfria oberoende av källträdets namngivning, och flyttar/omdöpningar i `SRC` påverkar inte asset-namn.

Posttyper (fält kan utökas, men inte döpas om utan versionshöjning):

```jsonl
{"key":"_meta","type":"meta","schema":1,"tool":"docmirror","version":"0.1.0","updated_at":"2026-12-10T14:03:22Z"}
{"key":"9mz1…","type":"doc","source_path":"avtal/avtal-2024.pdf","source_url":"file://filserver.example/projekt/avtal/avtal-2024.pdf","md":"avtal/avtal-2024.pdf.md","pages":12,"source_size":183422,"source_mtime":"2026-11-02T08:12:00Z","source_sha256":"…","route":"vlm","status":"ok","assets":["3fq7…","k8d2…"],"converted_at":"…"}
{"key":"3fq7…","type":"asset","path":"_assets/3f/3fq7….svg","image_sha256":"…","svg_params":"…","kind":"diagram","mode":"vector","width":1240,"height":877,"bytes":48211,"status":"ok","model":"baidu/Unlimited-SVG@<rev>","temperature":0.0}
{"key":"w2h9…","type":"asset","path":"_assets/w2/w2h9….jpg","image_sha256":"…","kind":"photo","mode":"raster","format":"jpeg","width":4032,"height":3024,"bytes":2811034,"status":"ok"}
```

Regler för indexet:

- Raderna sorteras på `type` och sedan `key`, så att filen ger stabila diffar.
- **Deduplicering:** innan en bild skickas till `svg-worker` slås `(image_sha256, svg_params)` upp i indexet. Finns en lyckad asset återanvänds den. Rasterassets dedupliceras på `image_sha256`. `svg_params` är en hash av de inställningar som påverkar resultatet (modellrevision, temperatur, storleksgränser, läge). Flera dokument kan alltså referera samma asset.
- Under körning skrivs ändringar till en append-only-journal i `/state`. `_index.jsonl` skrivs om atomiskt (temporärfil i samma katalog + rename) vid kontrollpunkter (konfigurerbart, t.ex. var 50:e fil) och vid körningens slut.
- Vid start stäms indexet av mot journal och `DST`: asset-filer som inte finns i index eller journal (från en avbruten körning) tas bort; `.md`-filer vars innehåll inte stämmer med indexet konverteras om.

### Invarianter för `DST`

Efter en avslutad eller avbruten körning gäller:

- `DST` innehåller bara: `_index.jsonl` i roten, bildfiler (`.svg` och rasterformat) under `_assets/`, `.md`-filer i det speglade trädet och kataloger. Inga loggar, manifest eller kvarlämnade temporärfiler, och inga bildfiler utanför `_assets/`.
- Temporärfiler skrivs i samma katalog som målfilen med prefixet `.docmirror-tmp-` (rename är bara atomisk inom samma filsystem) och städas vid start.
- Varje asset-id som någon `.md` refererar till finns både som fil och som `asset`-post i indexet, och varje `doc`-post pekar på en befintlig `.md`.

## Bilder: SVG eller originalraster

- Gäller PNG, JPEG, TIFF, BMP, WebP och GIF, både fristående och inbäddade i dokument. Flersidig TIFF: varje sida blir en egen asset. GIF: bara första bildrutan; det står i frontmatter att bilden är animerad.
- Hoppa över mycket små bilder (ikoner, spacers) under en konfigurerbar tröskel (standard: kortaste sidan < 32 px). Logga dem som överhoppade.
- **Klassificering före vektorisering:** bilder klassas som `diagram` (ritning, diagram, schema, skärmbild med text) eller `photo`. Använd Doclings bildklassificering om backenden erbjuder den (verifieras i Steg 0), annars en enkel heuristik i `docmirror` (t.ex. antal unika färger och kantandel). Tröskelvärden ska kunna konfigureras.
  - `diagram` → `svg-worker` (`mode: "vector"`).
  - `photo` → vektoriseras inte. Bilden skrivs till `_assets/` i det format den har (`mode: "raster"`): inbäddade bilder byte för byte som Docling levererar dem, fristående bildfiler som en kopia av källfilen. Ingen omkodning eller nedskalning.
- Validera att SVG:n är välformad XML med `<svg>` som rot. Om modellen inte ger en komplett `<svg>`: försök igen en gång, och faller sedan tillbaka på originalrastret (`mode: "raster"`, `status: "vector_failed"` i indexet; dokumentet får status `partial`). Avbryt aldrig hela körningen.
- Temperatur: standard 0, konfigurerbar (Unlimited-SVG rekommenderar 0–0,3 för ritningar och diagram).
- Övre gränser (konfigurerbara): `max_tokens` till `svg-worker` (standard 30000) och största tillåtna SVG i byte. En SVG som är för stor räknas som misslyckad och faller tillbaka på originalrastret.
- Med `--no-svg` skrivs alla bilder som originalraster.
- Textextraktion (OCR/VLM via Docling) görs oberoende av om bilden vektoriseras, så att bildtexten hamnar i `.md` även för foton och misslyckade SVG:er.

## Körning och robusthet

- CLI i `docmirror`-containern, t.ex.:
  `docker compose run --rm docmirror convert /src /dst [--model 500m|2b] [--no-svg] [--no-vlm] [--workers N] [--dry-run] [--force] [--force-svg] [--prune] [--include-hidden]`
  samt `docmirror evaluate …` och `docmirror healthcheck`.
- **Inkrementellt:** snabb kontroll mot storlek + mtime i indexet; vid avvikelse beräknas SHA-256 och jämförs. Bara nya eller ändrade filer konverteras, om inte `--force` anges.
- **`--force`** konverterar och skriver om **alla** `.md`-filer och berörda index-poster, även om källan är oförändrad, så att ändringar i verktyget (format, markörer, normalisering, modellversioner) slår igenom. Asset-id:n behålls för bilder som fortfarande finns; SVG:er genereras om bara om `svg_params` har ändrats eller `--force-svg` anges (det är den dyra delen).
- `--prune` tar bort `.md` vars källfil inte längre finns, deras `doc`-poster, och assets som inget dokument längre refererar. Det görs aldrig som standard.
- Följ inte symlänkar som standard. Hoppa över dolda filer och kataloger, med en flagga för att ta med dem.
- **Undantag (t.ex. klass 4-data):** konfigurerbara `exclude`-mönster (glob) samt en markörfil, `.docmirror-ignore`, som gör att katalogen och allt under den hoppas över. Undantagna filer får **ingen** `.md` och ingen post i indexet; de räknas bara i sammanfattningen. Om något redan finns i `DST` för en sökväg som nu är undantagen, tas det bort vid nästa körning, även utan `--prune`.
- Hoppa alltid över temporära kontorsfiler (`~$*`, `.~lock.*#`, `*.tmp`) och listan ska vara konfigurerbar.
- Fel i en enskild fil loggas och körningen fortsätter. Avsluta med en sammanfattning: antal per status, totaltid, sidor/s, bilder/s, antal återanvända assets och lista över misslyckade filer.
- Loggar (strukturerade, JSON-rader) skrivs till `/state/logs/` och till stdout för `docker compose logs`.
- Tidsgränser och omförsök (med backoff) för alla HTTP-anrop. Om en tjänst inte svarar markeras berörda filer `failed` med orsak; körningen fortsätter.
- Samtidighet begränsas per tjänst (t.ex. `svg-worker` körs med `--max-num-seqs 1`); `--workers` styr crawl- och I/O-parallellism.

## Struktur och kvalitet

- Cargo-workspace med tydlig modulindelning, t.ex.: `crawler`, `router`, `clients/` (`docling` med adapter för `rs`/`py`, `svg`), `images` (tröskel, klassificering, dedup, formatdetektering), `svg_validate`, `writer` (atomisk skrivning, frontmatter, relativa länkar), `index` (JSONL, journal, avstämning, ID-generering), `paths` (NFC, kollisioner, reserverade namn), `config`, `cli`, `evaluate`.
- `docker/` innehåller `docmirror.Dockerfile` och `svg-worker.Dockerfile` (se "Bygge och utvecklingsmiljö"). `compose.yaml` ligger i projektroten.
- Konfiguration via `config.toml` (monteras in i `docmirror`), med möjlighet att överstyra från CLI och miljövariabler.
- Tester med `cargo test`: crawl och spegling av sökvägar, namnkollisioner (NFC, skiftläge, suffix), reserverade namn, relativa länkar till `_assets/`, frontmatter, `source_url` (inkl. URL-kodning av svenska tecken), källrad, lägesmarkörer per format, bildtextblock, textnormalisering, undantag och `.docmirror-ignore`, indexformat och sortering, ID-unikhet och återanvändning, deduplicering, inkrementell körning, avstämning efter avbruten körning, prune och fel i SVG-steget. Docling och `svg-worker` mockas med en lokal HTTP-mock (t.ex. `wiremock`). GPU-beroende integrationstester markeras `#[ignore]` och körs uttryckligen i compose. Alla tester körs i containrar (se nästa avsnitt).
- Testkorpus i `tests/fixtures/` med minst: textbaserad PDF, skannad PDF, DOCX med bild, PPTX, XLSX, HTML, en PNG med ett diagram, ett foto, en flersidig TIFF, en fil i ett format som inte stöds, och ett par som kolliderar (`Rapport.pdf`/`rapport.pdf`, samt samma namn i NFC och NFD). Ta med svenska tecken i både filnamn och innehåll.

## Bygge och utvecklingsmiljö

Projektet får inte kräva någon lokal byggmiljö. Allt (bygge, formatering, lint, test, utvärdering) görs med flerstegsbyggen och containrar; det enda som krävs på värden är Docker eller Podman (med BuildKit/Buildah) och en editor.

### `docker/docmirror.Dockerfile`

Ett flerstegsbygge där varje steg kan väljas med `--target`:

| Steg | Bas | Innehåll |
|---|---|---|
| `toolchain` | `rust:<version>-alpine` (låst med digest; Alpine ger musl direkt) | Rust, `rustfmt`, `clippy`, `cargo-chef`, byggberoenden för musl |
| `planner` | `toolchain` | `cargo chef prepare` → beroenderecept |
| `deps` | `toolchain` | `cargo chef cook --release` (cachar beroenden separat från egen kod) |
| `builder` | `deps` | `cargo build --release --locked --target x86_64-unknown-linux-musl` |
| `lint` | `deps` | `cargo fmt --check` och `cargo clippy --locked -- -D warnings` |
| `test` | `deps` | `cargo test --locked` (mockade tjänster, ingen GPU) |
| `runtime` | **`scratch`** | Bara den statiska binären, `config.toml`-exempel och licensfiler; numerisk icke-root-`USER` |

- `runtime` är standardsteget och det enda som används av `docmirror`-tjänsten i `compose.yaml`.
- `RUN --mount=type=cache` används för cargo-registret och `target/` (fungerar i både BuildKit och Buildah).
- `Cargo.lock` checkas in och alla byggen körs med `--locked`.
- `.dockerignore` utesluter `target/`, testutdata som inte behövs och allt som inte ska in i byggkontexten.

### `docker/svg-worker.Dockerfile`

Flerstegsbygge på Unlimited-SVG:s låsta `vllm/vllm-openai`-version: ett steg applicerar och verifierar processor-patchen (bygget ska fallera om patchen inte går att applicera exakt), slutsteget innehåller bara den patchade avbilden och startkommandot. Modellvikter bakas inte in; de ligger i `models`-volymen.

### Utvecklarkommandon

Exponeras som compose-tjänster i profilen `dev` (källkoden bind-monteras, cargo-cache i namngivna volymer), så att samma kommandon fungerar på Windows, Linux och macOS:

```
docker compose --profile dev run --rm fmt      # cargo fmt (skriver i källträdet)
docker compose --profile dev run --rm lint     # fmt --check + clippy
docker compose --profile dev run --rm test     # cargo test
docker compose build docmirror                 # bygger runtime-avbilden (FROM scratch)
docker compose --profile gpu run --rm docmirror evaluate …
```

`docker build --target lint .` och `docker build --target test .` ska ge samma resultat som compose-tjänsterna och är det som en framtida CI kör. En `.devcontainer/` baserad på `toolchain`-steget får läggas till för editorstöd (rust-analyzer), men får inte krävas.

## Utvärdering (PoC-delen)

Underkommandot `docmirror evaluate` kör korpusen och skriver en rapport till `/state/reports/eval-<datum>.md`, utanför `DST`, med:

- Tid och genomströmning per filtyp, modell (500M jämfört med 2B) och Docling-backend (`rs` jämfört med `py`).
- Antal och andel filer per status.
- Om bildtext blir sökbara `<text>`-element i SVG:n eller ritas som banor (fråga från omvärldsanalysen): andel av Doclings bildtext som återfinns som `<text>` i motsvarande SVG.
- Andel lyckade SVG-konverteringar per bildklass, median- och maxstorlek på SVG, andel återanvända assets.
- Bilder sida vid sida (original och SVG renderad till PNG med `resvg`) för manuell granskning; bilderna ligger under `/state/reports/`.
- Iakttagelser om tabeller, formler, svensk text och flerkolumnslayout.
- **Sök- och spårbarhetstest:** `tests/fixtures/questions.jsonl` innehåller 20–30 frågor mot korpusen, var och en med sökord och förväntad källa och läge (t.ex. `avtal/avtal-2024.pdf`, `page=3`). Utvärderingen kör `rg` med sökorden mot `DST`, löser upp träffen till källa och läge enligt reglerna under "Spårbarhet till originalet" och rapporterar andelen frågor där rätt källa och rätt läge hittas. Minst en fråga ska bara kunna besvaras via text i en bild. Det här testet ska kunna köras om mot verkliga frågor i piloten.

## AGENTS.md

Skapa `AGENTS.md` i projektroten innan du skriver kod. Den ska innehålla:

1. Projektets syfte i 2–3 meningar.
2. Arkitektur: containrar, moduler, dataflöde, och varför `docmirror` bara pratar HTTP och är `FROM scratch`.
3. Utdatakontraktet (strukturen, indexet, källrad, lägesmarkörer, bildtextblock och reglerna ovan), formulerat som invarianter som aldrig får brytas. Formatet för källrad och markörer är ett publikt gränssnitt mot sökskillen och får bara ändras med versionshöjning av `schema` i indexet.
4. Kommandon för bygge, körning (per compose-profil), tester och utvärdering, alla via containrar. Agenten får inte anta eller installera en lokal Rust-verktygskedja.
5. Kodkonventioner: `rustfmt`, `clippy -D warnings`, `cargo test`, inga nya crates utan motivering, ingen `unsafe` utan motivering, all kod och alla identifierare på engelska, dokumentation på svenska.
6. Saker agenten aldrig får göra: skriva till källträdet, lägga annat än det som invarianterna tillåter i `DST`, länka in ML-runtimes i `docmirror`, patcha paket utanför `svg-worker`-avbildens build, öppna utgående nätverk från `backend`-nätverket, eller checka in modellvikter eller testdata med personuppgifter.
7. En sektion "Öppna frågor / beslut" som du fyller i under arbetet.

## Arbetsordning

1. Steg 0 och rapport till mig.
2. `AGENTS.md`, Cargo-workspace, `config.toml`, `compose.yaml` (med tjänsterna som stubbar och profilen `dev`), `docmirror.Dockerfile` med alla steg, och testkorpus. Klart när `lint`, `test` och `runtime` byggs grönt utan något installerat utöver container-runtime.
3. Crawler, router, paths, writer och index (inkl. journal och avstämning) med mockade tjänster. Få speglingen och testerna gröna först.
4. Docling-adapter och native-konvertering (`rs`-backend först, sedan `py`).
5. `granite-vlm` och VLM-vägen med Granite Docling V2.
6. `svg-worker`-avbilden, SVG-klient, klassificering och deduplicering.
7. Utvärdering och första rapport.

Gör en commit efter varje steg med ett beskrivande meddelande.

## Beslut

- **Behörigheter (2026-12-10):** PoC:n körs på **en** icke-känslig källkatalog med enhetliga rättigheter, med ett separat speglat `DST` och central `_assets/` enligt den här specen. Bakgrund: omvärldsanalysen lägger Markdown bredvid originalet så att den ärver katalogens rättigheter; ett separat `DST` med delade assets håller bara om hela `DST` har samma eller snävare åtkomst än `SRC`. `DST` ska därför ha samma åtkomst som `SRC`, och det skrivs in i `AGENTS.md` och README. Ett "sidecar"-läge (`.md/` bredvid originalet, lokala assets, ingen deduplicering över kataloggränser) tas upp senare om det blir aktuellt. Koden ska inte förbereda för det utöver att `writer` och `index` hålls separerade från val av målplats.

- **Indexets innehåll (2026-12-10):** `_index.jsonl` innehåller bara metadata, aldrig extraherad text. All sökbar text finns i `.md`-filerna, så att en sökning över hela `DST` inte ger dubbla träffar.
- **Foton (2026-12-10):** foton vektoriseras inte. De ligger kvar i det rasterformat Docling levererar (eller källfilens format för fristående bilder) under `_assets/`. Samma reserv gäller när vektorisering misslyckas.
- **`--force` och tidsstämpel (2026-12-10):** `converted_at` ligger kvar i frontmatter. `--force` skriver alltid om alla `.md`-filer, eftersom verktyget utvecklas och nya egenskaper ska slå igenom. Dyr SVG-generering upprepas bara när `svg_params` ändrats eller med `--force-svg`.
- **Ingen lokal byggmiljö (2026-12-10):** allt bygge, test och lint sker i flerstegsbyggen och containrar.
- **Skrivfel per fil (2026-12-11):** kan en `.md` inte skrivas (för långt namn, ogiltigt tecken, en fil eller katalog i vägen) listas filen som misslyckad (slutkod 2). Ingen indexpost skrivs för det nya resultatet och filen försöks igen nästa körning. Bara fel i index, journal eller `DST` som helhet avbryter körningen.
- **Tecken i målsökvägen (2026-12-11):** `\` blir `＼` (U+FF3C) och styrtecken blir `�` (U+FFFD) i `.md`-sökvägen. `source_path` och `source_url` är alltid exakta.
- **En state-volym per `DST` (2026-12-11):** `DST` får ett id (`_meta.dst_id`) som står i journalens huvud. En journal som hör till ett annat `DST` avbryter körningen, om den inte körs med `--discard-journal`. `state_dir` och `DST` får inte ligga i varandra eller i `SRC`, och `SRC` inte i dem. Kontrollen görs på kanoniska sökvägar.
- **Omförsök efter transportfel (2026-12-11):** når docmirror inte VLM- eller SVG-tjänsten (tidsgräns, 5xx efter omförsök) skrivs innehållet ändå (`partial`) och dokumentet markeras `needs_retry` i indexet. Det konverteras om vid nästa körning tills det lyckas. Ett ogiltigt modellsvar försöks inte igen med samma `svg_params`.
- **Nedstängning (2026-12-11):** vid SIGTERM/SIGINT startas inga nya filer. Pågående filer får `shutdown_grace_secs` på sig, sedan skrivs kontrollpunkt och körningen avslutas med slutkod 130. Vid SIGKILL eller strömavbrott återställs invarianterna av avstämningen vid nästa start: journalen spelas upp och temporärfiler, föräldralösa assets och `.md` utan post tas bort eller konverteras om.
- **Ändringsdetektering (2026-12-11):** `source_mtime` lagras med nanosekunder. Filer med mtime nära körningens start kontrolleras alltid med SHA-256.
- **Oläsbara källor (2026-12-11):** utdata för kataloger och filer i `SRC` som inte kunde läsas behålls i körningen, även med `--prune`, och listas som varning.
- **Storleksgräns (2026-12-11):** källfiler större än `max_file_size` (standard 512 MiB) konverteras inte. De får en `.md` med status `unsupported` och orsaken "filen är större än max_file_size".
- **Markörer i källtext (2026-12-11):** text i källan som ser ut som `<!-- docmirror:` eller `<!-- /docmirror:` skrivs som `&lt;!-- docmirror:` och kan inte förväxlas med verktygets markörer.
- **Undantag (2026-12-11):** `exclude`, temp-mönster och markörfilen jämförs i Unicode NFC och (standard, `exclude_case_insensitive`) skiftlägesokänsligt. Reserverade namn i `SRC`-roten som är undantagna stoppar inte körningen.

- **Bevakning i stället för nattlig timer (WP11, 2026-12-11):** `docmirror watch SRC DST` är standarddriften. Den kör det inkrementella passet vid start, vid filhändelser och med ett polltidur, och gör själv den nattliga fulla avstämningen (SHA-256 av alla filer). Målmiljön är både Linux-värdar och Docker Desktop: polling fungerar överallt, inotify bara där monteringen ger händelser (lokala Linux-filsystem; inte Windows-sökvägar via 9p, SMB/CIFS eller NFS). inotify används genom craten `inotify` (ISC, redan godkänd), inte `notify` (CC0-1.0 står inte bland de godkända licenserna). Filer som ändrats inom settle-tiden skjuts upp, och en spärr hindrar massborttagning när `SRC` är tomt eller när en för stor andel försvinner. Underlag: `docs/utredning-bevakning.md`. Realtidstriggers är därmed inte längre utanför PoC:n; sövning av modelltjänsterna i `gpu` med vLLM:s sömnläge (WP11.2, beslut 0120) är valfri (`MODEL_GATE=vllm-sleep`) och ännu inte verifierad på GPU; stopp av CPU-tjänsterna vid tomgång (11.4, `svcctl`) görs inte (beslut 0119). Nattlig körning med timer på värden stöds inte längre; `convert` finns kvar för engångskörningar (beslut 0118, 2026-12-12).

## Utanför PoC:n

- Sidecar-läge och flera källkataloger med olika behörigheter (se "Beslut").

- Format som Docling inte klarar (Visio, PST, XPS, HEIC, arkiv, statistikfiler; se omvärldsanalysen) blir `unsupported` i PoC:n. De kan senare hanteras av en separat förkonverteringscontainer som `docmirror` anropar på samma sätt som `docling`.
- Mejl, Gitea och själva sökskillen (realtidstriggers: se "Beslut", WP11). Formatet för källrad, lägesmarkörer och index ska dock vara stabilt nog att skillen kan byggas direkt mot det.
- **Modellerna på CPU och fjärrmotorer (WP10, 2026-12-11):** Granite Docling V2 och Unlimited-SVG kan köras utan GPU i egna små avbilder (`granite-cpu`, `svg-cpu`: python-slim, låsta CPU-hjul, icke-root, skrivskyddade, vikter från volymen `models`), i profilerna `cpu-vlm`, `cpu-svg` och `cpu-vlm-vllm` (Granite i vLLM:s CPU-avbild). De går också att köra på en annan maskin bakom ett OpenAI-kompatibelt API (profilen `remote`, https med inbyggda rotcertifikat eller egen CA, API-nyckel som Bearer, aldrig loggad, bara ur miljön). Granite 500M på CPU tar 13–17 s per lätt sida och under 1 GiB RAM. Unlimited-SVG tar 1,5–2 minuter för ett enkelt diagram och upp till en timme för ett komplext, och behöver cirka 13 GiB RAM under laddningen. SVG på CPU passar därför för små mängder och nattkörningar med lång tidsgräns. GPU-profilen är oförändrad.
- **Sidmarkörer på VLM-vägen (WP10, 2026-12-11):** en flersidig PDF som går VLM-vägen konverteras sida för sida, så att varje sida får sin `page=N`-markör. Docling-rs VLM-väg ger annars ingen proveniens.
