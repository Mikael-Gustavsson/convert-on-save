# Moduler i `crates/docmirror/src/`

Syfte: vilken modul som ansvarar för vad, och i vilket arbetspaket den kom till.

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
| `clients::gate` | `ModelGate`: väcker `granite-vlm`/`svg-worker` (vLLM:s sömnläge) före arbete och söver dem efter tomgång; `convert --sleep-after` ([modellgrind.md](modellgrind.md)) | 11 |
| `clients::docling` | Klient `rs`/`py` mot Docling, `DoclingConverter` (native och VLM), hälsokontroll; `schema` (serde-modell av DoclingDocument), `mapper` (DoclingDocument → mellanmodellen) | 5 |
| `clients::svg` | Klient mot `svg-worker`: `chat.completions` som Unlimited-SVG:s `infer_vllm.py`, modellkontroll | 7 |
| `images` | `ImageProcessor`-söm, `RasterProcessor` (format, dimensioner, tröskel, dedup), `multipage` (flersidig TIFF → PNG per sida), `classify` (diagram/foto), `preprocess` (Unlimited-SVG:s förbehandling), `vector::SvgProcessor` (dedup, `svg-worker`, omförsök, reserv) | 4, 5, 7 |
| `svg_validate` | Extraktion (`<svg\b.*?</svg>`), XML-validering, `<svg>`-rot, storleksgräns, `<metadata>` | 7 |
| `evaluate` | `evaluate SRC DST`: `convert` i processen per kombination (backend × modell), `Recorder` (originalraster för vektorassets); `questions` (sök- och spårbarhetstestet, delas med testerna), `metrics` (status, SVG-statistik, bildtext som `<text>`, fakta per `.md`), `render` (`resvg` SVG → PNG), `report` (Markdown) | 8 |
| `watch` | `watch SRC DST` (WP11): loop runt `pipeline::run_until`; `scheduler` (ren tillståndsmaskin: polltidur, debounce, sammanslagning, uppskjutna filer, full avstämning), `events` (inotify i egen tråd), `mountinfo` (filsystemstyp → inotify ja/nej), `tz` (POSIX TZ, nästa klockslag), `status` (`watch-status.json`, hälsokontroll) | 11 |
