# Measured results

Purpose: results and times measured per work package (the corpus in `tests/fixtures/corpus/`, the development machine without NVIDIA GPU). The reports are in `reports/`. The mock's figures are not quality measures.

## WP5

**Results against the corpus (CPU, native, Tesseract `swe`, no VLM/SVG):** all 25 questions in `questions.jsonl` are found with the right location (text 12/12, table 5/5, image-text 4/4, ocr 4/4), including `q23` (TIFF page 2) thanks to the splitting. The second run converts 0 files.

## WP6

**Results:** the profile `mock` on the corpus: only `avtal/skannat-avtal.pdf` went VLM (`route: vlm`, `VLM-MOCK` text, `vlm_model`/`vlm_model_revision` in front matter); the invariants hold; questions 23/25, where the only misses are q06/q07 (the scanned PDF's text has been replaced by the mock). The second run converts 0 files. The profile `cpu` is unchanged with 25/25 and 0 on the second run. Docling sent `prompt <doclang>`, `skip_special_tokens:false`, `temperature 0`, `max_tokens 8192` and `mm_processor_kwargs {"fine_route":true}` to the mock.

## WP7

**Results (the corpus, the runtime image):** the profile `mock` with `MOCK_SVG=ok`: 6 assets, 5 `diagram/vector/ok` (the org chart, the PPTX chart, the DOCX schedule, two TIFF pages) and 1 `photo/raster/ok` (`fjällbild.jpg`), 5 SVG calls; second run 0 conversions and 0 calls; `--force` rewrites all 14 `.md` with 0 new calls (6 reused assets); `--force-svg` 5 new calls with the same ids. Questions 23/25 (only q06/q07, mock VLM), the invariants hold. With `MOCK_SVG=broken`: 5 `diagram/raster/vector_failed` (two calls per image, 0 and 0.3), the documents `partial`, questions 23/25, second run 0. The profile `cpu`: 5 `diagram/raster/ok` + 1 `photo/raster/ok`, questions 25/25, second run 0.

## WP8

**Results:** the corpus with the runtime image, the reports in `reports/`. The profile `cpu` (`reports/eval-2026-12-10-cpu.md`, `rs`, Tesseract `swe`, no VLM/SVG): 14 documents, 12 `ok` and 2 `unsupported` (ZIP, DWG), questions 25/25 (text 12/12, table 5/5, image-text 4/4, ocr 4/4), the invariants hold, 18 of 18 search terms with å/ä/ö verbatim, no suspected encoding problems; 15.4 s wall time (0.9 files/s; TIFF 10.6 s, PNG 6.7 s and PDF 5.3 s per file are the slowest); 5 diagrams and 1 photo as raster without SVG attempts. The profile `mock` with `MOCK_SVG=ok` (`reports/eval-2026-12-10-mock.md` + `eval-2026-12-10-mock/`, 144 kB): 12 `ok`, 2 `unsupported`, questions 23/25 (only q06/q07, the mock VLM replaces the scanned PDF's text), 5/5 diagrams to SVG (100 %), median and max 438 B (the mock's fixed SVG), 0 of 51 image-text words as `<text>` (the mock's SVG has only `VLM-MOCK-SVG`), the invariants hold. The mock's figures are not quality measures; the real SVG and VLM measurements require a GPU machine. The image directory was renamed to `eval-2026-12-10-mock/` when copied into the repo (links adjusted).

## WP9

**Results:** `scripts/release-check.sh --allow-dirty --update-reports` green on the development machine (Windows, Docker Desktop, no NVIDIA GPU): git 0 s, compose 4 s, build and image checks 192 s, itest + itest-mock 122 s, e2e `cpu` 34 s (25/25, second run 0, `--force` 14, invariants), e2e `mock` 64 s (`ok`: 5 SVG, 23/25; `broken`: 5 `vector_failed`, 4 documents `partial`, invariants), svg-worker and GPU skipped. A second run with `--gpu` gave the same result (build 208 s, itest 89 s, e2e 32 s and 64 s) and step h `skipped (no GPU)`. The check found no errors in the code; in the script the GPU probe was fixed (see above) as well as `--update-reports` leaving old images behind for the same report name.

## WP10

**Measured on the development machine** (Docker Desktop, 8 vCPU, 15 GiB, no GPU): `granite-cpu` 500M loads in 7.7 s and takes 0.75 GiB. A light page takes 13–17 s (1819 prompt tokens, 75–101 output tokens), a dense page 134 s, and `skannat-avtal.pdf` (2 pages) 33 s from start to finish, with correct Swedish text and `page=1`/`page=2`. `svg-cpu` loads in 43–46 s with a peak of about 13 GiB (hence 14g). After loading it takes 2.3 GiB and during generation about 5 GiB. The org chart gave 640 tokens in 102 s (6.3 tok/s), valid SVG. Without `malloc_trim` after loading, RSS stayed at 11 GiB and the process was killed by OOM at the first call. The evaluation: `reports/eval-2026-12-11-cpu-vlm.md`.

## WP11

**Measured** (the development machine): in-process inotify about 0.3 s (debounce 200 ms) versus polling about 1.0 s (poll 1 s). Live test in `mock` (settle 2 s, debounce 2 s): inotify new/changed/deleted file 2.1/2.1/2.1 s. Polling at 5 s: 2.3/3.9/5.0 s. Windows bind mount (9p) becomes polling only, as it should.

## First run on real documents (2026-12-17)

**Measured** (release 0.1.2, the standalone `deploy/compose.yaml`, default mode without models; laptop with 8 cores and 32 GB RAM, Docker Desktop with 8 CPUs and 15 GiB, SRC and DST as Windows bind mounts): a project share of 1,989 files (2.6 GB) copied from Teams, of which 723 DOCX, 699 PDF, 131 PPTX and 101 XLSX. The first pass took 2 h 7 min (7,635 s): 15.6 files and 67 pages per minute on average, 8,569 pages in all. The pace was uneven: 488, 416, 561 and 393 files in the first four half-hours, and 130 in the last 7 minutes.

| Status | Files | Comment |
|---|---|---|
| `ok` | 1,799 (90.5 %) | |
| `partial` | 70 (3.5 %) | All DOCX, all because of embedded SVG images (211 images) |
| `unsupported` | 119 (6.0 %) | 56 EPS, 20 DOC, 13 INI, 8 MSG, 7 ZIP, 15 others |
| `failed` | 1 | A large-format PDF (a roll-up banner) over docling's render limit |

`docling` used about 4–5.5 CPUs and 1.5 GiB, sampled during the pass. The eight polling passes that followed took 79–104 s each, with only the failed file to retry; docling rejected it in about 30 ms, so the time is spent elsewhere ([oppna-fragor.md](oppna-fragor.md), "Real documents").
