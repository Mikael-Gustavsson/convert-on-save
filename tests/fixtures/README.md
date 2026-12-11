# Testdata (`tests/fixtures/`)

All testdata är **syntetisk**. Personnamn, företag och adresser är påhittade (NFR-09).

| Sökväg | Innehåll |
|---|---|
| `corpus/` | Testkorpus: ett källträd (`SRC`) med svenska namn och innehåll. Genereras av `tools/fixtures/gen_corpus.py`. |
| `questions.jsonl` | 25 sökfrågor mot korpusen (sök- och spårbarhetstestet i `docmirror evaluate`). Genereras av samma skript. |
| `docling-responses/` | Råsvar från `docling-rs-serve` (Steg 0) som mockdata. Rör inte. |
| `docling-responses/corpus/` | Råsvar från `docling-rs-serve` för filer i `corpus/` (WP2, se nedan). |
| `docling-responses/vlm-granite-500m-*.json` | Råsvar från `docling-rs-serve` 2.100.1 med `pipeline=vlm` mot riktig Granite Docling V2 500M på CPU (WP10, `skannat-avtal.pdf`): hela dokumentet (`scanned`) och `pages=1-1`/`pages=2-2` (`page1`, `page2`). Alla `prov` är tomma (modellen skriver `<location value="N"/>`); `pages` har sidnumret. Regressionstestet `wp10_vlm_page_markers`. |
| `probe-inputs/` | Indata och skript från Steg 0 (`gen.py`, `gen2.py`, `mockvlm.py`). Rör inte. |

## Generera om korpusen

```sh
docker compose --profile dev run --rm fixtures
```

Tjänsten bygger `docker/fixtures.Dockerfile` (Python 3.12 låst med digest, låsta versioner av reportlab, python-docx, python-pptx, openpyxl och Pillow), bind-monterar repot på `/work` och kör utan nätverk. `corpus/` töms och skrivs om, och `questions.jsonl` skrivs om.

Ändra fakta och frågor **bara i `gen_corpus.py`**, aldrig i de genererade filerna. Varje fråga hör till ett faktum (`F(...)` med `Q(...)`) i samma datastruktur som texten som skrivs in i dokumentet, så att frågor och korpus inte kan glida isär. Skriptet avbryter om en frågas första sökord förekommer i någon annan källfil än den förväntade.

### Determinism

Två körningar ger byte-identiska filer (kontrollerat med `sha256sum` över `corpus/` och `questions.jsonl`). Det som gör det möjligt:

- fasta frön (`random.Random("<frö>:<fil>")`, ett per fil); brus skapas med `randbytes`, inte med Pillows egna brusfunktioner;
- reportlab i `invariant`-läge (fast `CreationDate`/`ModDate` och `/ID`);
- fasta kärnegenskaper (`created`, `modified`, `lastPrinted`, författare) i DOCX/PPTX/XLSX;
- alla zip-baserade filer (DOCX, PPTX, XLSX, ZIP) skrivs om med fast tidsstämpel (2024-01-01 12:00), fasta filattribut och oförändrad postordning, och datumen i `docProps/core.xml` skrivs över (openpyxl sätter annars `modified` vid sparning);
- typsnittet är Bitstream Vera som följer med reportlab, inte ett systemtypsnitt.

Kvarvarande källor till skillnader: andra versioner av biblioteken eller av zlib/libjpeg/libtiff i Pillow-hjulet (t.ex. på `linux/arm64` i stället för `linux/amd64`) kan ge andra bytes för PNG, JPEG, TIFF och deflate-komprimerade zip-poster. Innehållet blir detsamma. Filernas mtime på disk sätts av filsystemet vid generering och är inte fast.

## Filer i korpusen

| Fil | Testar |
|---|---|
| `avtal/Avtal 2024 – leverantör.pdf` | PDF med textlager, 4 sidor, olika fakta per sida (`page=`-markörer), tabell på sidan 3. Tankstreck och mellanslag i filnamnet (URL-kodning). |
| `avtal/skannat-avtal.pdf` | Skannad PDF utan textlager: två sidor renderade som gråskalebild (200 dpi, lätt roterade, brus och fläckar, JPEG). Routing till VLM/OCR. |
| `mötesanteckningar/protokoll-styrgrupp.docx` | DOCX med rubriker, punktlista, tabell och inbäddad PNG (tidplan) med text som bara finns i bilden. Inga sidmarkörer. |
| `presentationer/Projektöversikt.pptx` | 5 bilder med olika fakta per bild (`slide=`), bild 3 har ett organisationsschema som PNG där namnen bara finns i bilden. |
| `ekonomi/budget.xlsx` | Två blad, `Budget 2025` och `Utfall Q3` (`sheet=`-markörer med mellanslag i bladnamnet). |
| `webb/om-projektet.html` | HTML med rubriker, lista och länk. |
| `bilder/organisationsschema.png` | Fristående diagram (16 färger, platta ytor) med text bara i bilden. Bildklass `diagram`. |
| `bilder/fjällbild.jpg` | Procedurellt "foto" 1200×800 med gradienter och brus, ingen text. Bildklass `photo`. |
| `bilder/skannad-sida.tiff` | Flersidig TIFF (2 sidor, svartvit CCITT G4, 200 dpi) med text. |
| `bilder/ikon.png` | 16×16 px, under tröskeln `images.min_side_px = 32` (ska hoppas över). |
| `övrigt/arkiv.zip` | Arkiv. Bör bli `unsupported` i docmirror, men obs: docling-rs packar upp zip och konverterar innehållet (se nedan). |
| `övrigt/ritning.dwg` | Format som Docling inte känner igen (AutoCAD-signatur + slumpbytes); docling-rs svarar 422. Ska bli `unsupported`. |
| `övrigt/anteckningar.md`, `övrigt/data.csv` | Markdown och semikolonseparerad CSV. |
| `.dold.txt` | Dold fil: ska hoppas över (FR-01). |
| `mötesanteckningar/~$protokoll-styrgrupp.docx` | Office-låsfil (temp-fil, ogiltig DOCX): ska hoppas över (FR-01). |
| `känsligt/.docmirror-ignore`, `känsligt/löner.txt` | Undantagen katalog: varken `.md` eller indexpost (FR-01, FR-17). |

Kodord som **aldrig** får hittas i `DST` (negativtest för undantagen): `Blåbärssoppa` (`.dold.txt`), `Hjortronkräm` (`~$protokoll-styrgrupp.docx`), `Lingonsylt` (`känsligt/löner.txt`). De finns i `NEGATIVE_CODEWORDS` i skriptet.

**Inte med i korpusen:** filnamn som bara skiljer i skiftläge (`Rapport.pdf`/`rapport.pdf`) och namn i NFD-form. De kan inte checkas ut på Windows (och git på Windows/macOS normaliserar dem), så sådana par skapas i testerna inne i Linux-containern (FR-19).

## `questions.jsonl`

En JSON-post per rad:

```json
{"id": "q04", "question": "Vad kostar det höj- och sänkbara skrivbordet?", "keywords": ["Fjällbacka", "7 990"],
 "expected_source": "avtal/Avtal 2024 – leverantör.pdf", "expected_loc": {"page": 3}, "via": "table"}
```

- `keywords`: bokstavliga strängar som ska stå på samma rad i träffen. `docmirror evaluate` (och testerna) matchar dem skiftlägesokänsligt, som `rg -i -F`; rapporten räknar dessutom om sökord med å/ä/ö står ordagrant. `keywords[0]` förekommer bara i den förväntade källan.
- `expected_source`: sökväg relativt korpusens rot, exakt som på disk (NFC).
- `expected_loc`: `{"page": n}`, `{"slide": n}`, `{"sheet": "namn"}` eller `null` (DOCX, HTML, MD, CSV, fristående PNG).
- `via`: hur faktumet når texten: `text`, `table`, `image-text` (text i en bild), `ocr` (skannad sida). `vlm` är reserverat för frågor som bara VLM-vägen klarar.

Fördelning: 12 `text`, 5 `table`, 4 `image-text`, 4 `ocr` (2 i skannad PDF, 2 i TIFF).

## `docling-responses/corpus/`

Svar från `docling-rs-serve:2.100.1` (CPU, samma digest som i `compose.yaml`), `POST /v1/convert` med `file=@<fil>;filename=input.<ext>`, en `.md` (`to=md`) och en `.json` (`to=json`) per fil. Alla anrop hade `md_page_break_placeholder=<!-- page -->`. Övriga optioner:

| Fil | Källa | Optioner |
|---|---|---|
| `avtal-leverantor` | `avtal/Avtal 2024 – leverantör.pdf` | `do_picture_classification=true`, `do_picture_ocr=true` |
| `skannat-avtal` | `avtal/skannat-avtal.pdf` | `ocr_engine=tesseract`, `ocr_lang=swe` |
| `protokoll-styrgrupp` | DOCX | `do_picture_ocr=true`, `do_picture_classification=true` |
| `projektoversikt` | PPTX | `do_picture_ocr=true`, `do_picture_classification=true` |
| `budget` | XLSX | – |
| `om-projektet` | HTML | – |
| `organisationsschema` | PNG | `ocr_engine=tesseract`, `ocr_lang=swe`, `do_picture_ocr=true` |
| `skannad-sida` | TIFF | `ocr_engine=tesseract`, `ocr_lang=swe` |
| `fjallbild` | JPG | `do_picture_classification=true` |
| `anteckningar`, `data` | MD, CSV | – |
| `ikon.json` | PNG 16×16 | – (bara JSON) |
| `arkiv-zip.json` | ZIP | – (bara JSON; svaret är `{"results":[…]}` med ett dokument per fil i arkivet) |
| `ritning-dwg.error-422.json` | DWG | – (HTTP 422, `unrecognized extension '.dwg'`) |

Base64-bilder i `organisationsschema.json` och `projektoversikt.json` är ersatta med en giltig 1×1-PNG (`image.size` visar originalets storlek). `protokoll-styrgrupp.json` (tidplanen, cirka 4 kB) och `ikon.json` (16×16) har kvar sina riktiga inbäddade bilder.

Iakttagelser (native-vägen, CPU):

- Alla frågor utom `q23` går att besvara ur JSON-svaren. Sidor (`prov[].page_no`) stämmer för PDF, skannad PDF och PPTX (sidnummer = bildnummer). XLSX ger ett "page" per blad och en grupp per blad i `groups[]` (`"label": "sheet"`, `"name": "Budget 2025"`) med tabellerna som barn; `to=md` saknar bladnamn.
- **Flersidig TIFF: bara första sidan konverteras** (även med `pages=1-2`). `q23` (sidan 2) hittas inte. docmirror behöver dela upp TIFF-filen själv eller gå via VLM.
- **Fristående PNG:** OCR-texten finns i JSON (`texts[]` under bilden) men inte i `to=md`, som bara ger rubriken och `<!-- image -->`. `q20`/`q21` kräver alltså rendering från JSON.
- **Bild-OCR i PPTX** (`meta.description.text`, Tesseract) fångar alla rutor i organisationsschemat. Med mörkare rutfärg tappades de två översta rutorna, därför har schemat ljusa färger.
- Tesseract gav ett mindre OCR-fel i TIFF:en ("äv" i stället för "av"); sökorden är valda så att de inte påverkas.
- Fotot (`fjallbild.jpg`) ger inga `pictures[]` och ingen klassificering. Klassificering av fristående bilder måste göras i docmirror (heuristik).
- Tankstreck (–) i PDF-rubriker och HTML blir bindestreck (-) i Doclings text.

## `images/`

| Fil | Ursprung | Används av |
|---|---|---|
| `pptx-org-chart.png` | Organisationsschemat i `presentationer/Projektöversikt.pptx` så som `docling-rs-serve:2.100.1` levererar det (PNG-data-URI i `pictures[0]`, 1400×700, avkodad byte för byte); i `docling-responses/corpus/projektoversikt.json` är bilden ersatt med 1×1 | Klassificeringsheuristiken (`images::classify`, ska bli `diagram`) |
