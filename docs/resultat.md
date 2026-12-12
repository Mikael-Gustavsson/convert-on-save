# Uppmätta resultat

Syfte: resultat och tider som har uppmätts per arbetspaket (korpusen i `tests/fixtures/corpus/`, utvecklingsmaskinen utan NVIDIA-GPU). Rapporterna ligger i `reports/`. Mockens siffror är inga kvalitetsmått.

## WP5

**Resultat mot korpusen (CPU, native, Tesseract `swe`, ingen VLM/SVG):** alla 25 frågor i `questions.jsonl` hittas med rätt läge (text 12/12, table 5/5, image-text 4/4, ocr 4/4), även `q23` (TIFF sida 2) tack vare uppdelningen. Andra körningen konverterar 0 filer.

## WP6

**Resultat:** profilen `mock` på korpusen: bara `avtal/skannat-avtal.pdf` gick VLM (`route: vlm`, `VLM-MOCK`-text, `vlm_model`/`vlm_model_revision` i frontmatter); invarianterna håller; frågorna 23/25, där de enda missarna är q06/q07 (den skannade PDF:ens text har ersatts av mocken). Andra körningen konverterar 0 filer. Profilen `cpu` är oförändrad med 25/25 och 0 vid andra körningen. Docling skickade `prompt <doclang>`, `skip_special_tokens:false`, `temperature 0`, `max_tokens 8192` och `mm_processor_kwargs {"fine_route":true}` till mocken.

## WP7

**Resultat (korpusen, runtime-avbilden):** profilen `mock` med `MOCK_SVG=ok`: 6 assets, 5 `diagram/vector/ok` (organisationsschemat, PPTX-schemat, DOCX-tidplanen, två TIFF-sidor) och 1 `photo/raster/ok` (`fjällbild.jpg`), 5 SVG-anrop; andra körningen 0 konverteringar och 0 anrop; `--force` skriver om alla 14 `.md` med 0 nya anrop (6 återanvända assets); `--force-svg` 5 nya anrop med samma id:n. Frågor 23/25 (bara q06/q07, mock-VLM), invarianterna håller. Med `MOCK_SVG=broken`: 5 `diagram/raster/vector_failed` (två anrop per bild, 0 och 0,3), dokumenten `partial`, frågor 23/25, andra körningen 0. Profilen `cpu`: 5 `diagram/raster/ok` + 1 `photo/raster/ok`, frågor 25/25, andra körningen 0.

## WP8

**Resultat:** korpusen med runtime-avbilden, rapporterna i `reports/`. Profilen `cpu` (`reports/eval-2026-12-10-cpu.md`, `rs`, Tesseract `swe`, ingen VLM/SVG): 14 dokument, 12 `ok` och 2 `unsupported` (ZIP, DWG), frågor 25/25 (text 12/12, table 5/5, image-text 4/4, ocr 4/4), invarianterna håller, 18 av 18 sökord med å/ä/ö ordagrant, ingen misstänkt kodning; 15,4 s väggtid (0,9 filer/s; TIFF 10,6 s, PNG 6,7 s och PDF 5,3 s per fil är långsammast); 5 diagram och 1 foto som raster utan SVG-försök. Profilen `mock` med `MOCK_SVG=ok` (`reports/eval-2026-12-10-mock.md` + `eval-2026-12-10-mock/`, 144 kB): 12 `ok`, 2 `unsupported`, frågor 23/25 (bara q06/q07, mock-VLM:en ersätter den skannade PDF:ens text), 5/5 diagram till SVG (100 %), median och max 438 B (mockens fasta SVG), 0 av 51 bildtextord som `<text>` (mockens SVG har bara `VLM-MOCK-SVG`), invarianterna håller. Mockens siffror är inga kvalitetsmått; de riktiga SVG- och VLM-måtten kräver en GPU-maskin. Bildkatalogen döptes om till `eval-2026-12-10-mock/` vid kopieringen till repot (länkarna justerade).

## WP9

**Resultat:** `scripts/release-check.sh --allow-dirty --update-reports` grön på utvecklingsmaskinen (Windows, Docker Desktop, ingen NVIDIA-GPU): git 0 s, compose 4 s, bygge och avbildskontroller 192 s, itest + itest-mock 122 s, e2e `cpu` 34 s (25/25, andra körningen 0, `--force` 14, invarianter), e2e `mock` 64 s (`ok`: 5 SVG, 23/25; `broken`: 5 `vector_failed`, 4 dokument `partial`, invarianter), svg-worker och GPU hoppade över. En andra körning med `--gpu` gav samma resultat (bygge 208 s, itest 89 s, e2e 32 s och 64 s) och steget h `skipped (no GPU)`. Inga fel i koden hittades av kontrollen; i skriptet rättades GPU-provet (se ovan) och att `--update-reports` lämnade gamla bilder kvar vid samma rapportnamn.

## WP10

**Uppmätt på utvecklingsmaskinen** (Docker Desktop, 8 vCPU, 15 GiB, ingen GPU): `granite-cpu` 500M laddar på 7,7 s och tar 0,75 GiB. En lätt sida tar 13–17 s (1819 prompt-token, 75–101 utdata-token), en tät sida 134 s, och `skannat-avtal.pdf` (2 sidor) 33 s från början till slut, med rätt svensk text och `page=1`/`page=2`. `svg-cpu` laddar på 43–46 s med en topp på cirka 13 GiB (därav 14g). Efter laddningen tar den 2,3 GiB och under generering cirka 5 GiB. Organisationsschemat gav 640 token på 102 s (6,3 tok/s), giltig SVG. Utan `malloc_trim` efter laddningen låg RSS kvar på 11 GiB och processen dödades av OOM vid första anropet. Utvärderingen: `reports/eval-2026-12-11-cpu-vlm.md`.

## WP11

**Uppmätt** (utvecklingsmaskinen): i processen inotify cirka 0,3 s (debounce 200 ms) mot polling cirka 1,0 s (poll 1 s). Levande test i `mock` (settle 2 s, debounce 2 s): inotify ny/ändrad/borttagen fil 2,1/2,1/2,1 s. Polling med 5 s: 2,3/3,9/5,0 s. Windows-bindmontering (9p) blir bara polling, som det ska.
