# 0064 Klassificering av bilder (diagram/foto)

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP7; tidigare i `AGENTS.md`.

## Beslut

**Klassificering (`images::classify`):** Doclings klass (`model::Classification` med konfidens, ny i mellanmodellen) används när den finns och `use_docling_classifier` är på: `photo_classes = ["photograph"]` → foto; `heuristic_classes = ["other", "full_page_image", "page_thumbnail"]` (ny nyckel) och konfidens under `min_confidence` → heuristiken; alla övriga 22 klasser (diagram, ritningar, kartor, tabeller, skärmbilder, logotyper, ikoner, signaturer, streckkoder …) → diagram. Heuristiken räknar på högst cirka 512×512 punkter (var *n*:te pixel, utan omsampling) **unika RGB-färger** och **plan andel** (höger- och undergranne skiljer högst 2 per kanal): diagram om färgerna är högst `diagram_max_unique_colors` (1024) eller plan andel är minst `diagram_min_flat_ratio` (0,8, ersätter den oanvända `diagram_min_edge_ratio`). Kalibrering: organisationsschemat 16 färger/0,92, PPTX- och DOCX-diagrammen 16 färger/0,93, TIFF-sidorna 2 färger; `fjällbild.jpg` 23 523 färger/0,04 och `probe-inputs/photo.jpg` 44 836/0,57 → foto. Bilder som inte går att avkoda (t.ex. JPEG-i-TIFF) blir foto, alltså orört raster. Fristående JPEG:er avkodas också (inget "JPEG är alltid foto"), så att ett JPEG-diagram kan vektoriseras; `fjällbild.jpg` blir foto. Klassen räknas även med `--no-svg` (`kind` i indexet). De skannade TIFF-sidorna klassas som diagram och vektoriseras (två färger); det prövas i utvärderingen.

## Motivering

Doclings klass när den finns, annars en enkel heuristik.

## Konsekvenser

Tröskelvärdena är öppna, se [docs/oppna-fragor.md](../oppna-fragor.md).
