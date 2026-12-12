# Öppna frågor

Syfte: allt som ännu inte är verifierat eller beslutat, grupperat efter vad som krävs för att stänga frågan. Ursprunget (arbetspaket eller Steg 0) står i punkten eller inom parentes. En stängd fråga tas bort här och blir vid behov ett beslut i [docs/beslut/](beslut/README.md).

## Kräver GPU-maskin

- transformers-version i `vllm/vllm-openai:v0.35.0` (kräver ≥ 5.23.0 för Granite Docling V2); kontrolleras på GPU-maskin. *(Steg 0)*
- WP6, bara på GPU (`scripts/release-check.sh --gpu`): `gpu_live_granite`, att `granite-vlm` startar med skriptet (500m och 2b, offline med låst revision), `--gpu-memory-utilization` för 500m och 2b tillsammans med `svg-worker`, att vLLM v0.35.0 godtar `mm_processor_kwargs.fine_route` från docling, VLM-tider per sida och svensk kvalitet på `skannat-avtal.pdf`.
- WP7, bara på GPU: `gpu_live_svg`, att `svg-worker` startar (patchad processor, cuDNN 9.24 via `LD_LIBRARY_PATH`, `--compilation-config`, offline med låst revision) och svarar med giltig SVG på korpusens diagram vid temperatur 0 och 0,3 (Steg 0 punkt 5); `SVG_GPU_MEMORY_UTILIZATION` 0,55 tillsammans med `granite-vlm`; tid per SVG och hur ofta `max_tokens` 30000 eller `max_svg_bytes` 1 MiB slår i; om `top_k: 0` godtas av vLLM 0.33.0 (referensklienten skickar det).
- WP8, bara på GPU: `evaluate` i profilen `gpu` med riktiga modeller (andel bildtext som `<text>` i Unlimited-SVG:s utdata, SVG-storlekar, VLM-tider per sida, 500M mot 2B), och manuella iakttagelser i rapporten. `resvg` renderar inte text i `FROM scratch` (inga typsnitt); vill man se texten i PNG:erna kan rapporten köras med `--no-convert` i en avbild med typsnitt.
- GPU-minnesfördelningen: `--gpu-memory-utilization` 0,30 (`granite-vlm`) och 0,55 (`svg-worker`) är preliminära ([0011](beslut/0011-gpu-minne-preliminart.md), Steg 0 punkt 2).
- WP11.2, bara på GPU (`gpu_live_sleep`, `scripts/release-check.sh --gpu` startar med `MODEL_GATE=vllm-sleep`): att `granite-vlm` (vLLM 0.35.0 med MTP och `--api-server-count 2`) och `svg-worker` (vLLM 0.33.0, patchad) startar och sover med `--enable-sleep-mode`, väckningstiden, och att `/v1/models` svarar under sömn ([0120](beslut/0120-modellgrind-vllm-somn.md)). Fel rapporteras som buggar; standard är `MODEL_GATE=none`.

## Modellkvalitet och OCR

- Svensk kvalitet i Granite Docling V2 (svenska saknas i modellkortets språklista). *(Steg 0)*
- Om `ocr_lang = "swe+eng"` fungerar i docling-rs (bara `swe` är verifierat). *(Steg 0)*
- Klassificeringens tröskelvärden (`diagram_max_unique_colors`, `diagram_min_flat_ratio`) är kalibrerade på fyra syntetiska bilder; utvärderingen (WP8) ska pröva dem på verkliga foton, JPEG-diagram och skannade sidor. *(WP7)*

## CPU-modeller (WP10)

- Granite 2B på CPU är inte körd genom docling (bara direkt i Steg 0).
- `granite-cpu-vllm` är startad i Steg 0 men inte körd genom docmirror.
- SVG-kvaliteten på CPU är bara prövad på organisationsschemat.

## Fjärrmotorer

- Profilen `remote` är testad mot TLS-mockar, inte mot en riktig fjärrtjänst *(WP10)*.

## Docling-backends

- `py`-backenden är testad mot mock och compat-fixturen, inte mot en körande `docling-serve` (profilen `docling-py`); särskilt `ocr_lang` (Tesseract-kod `swe` mot BCP-47 `sv`) och VLM-preset behöver verifieras. *(WP5)*

## Bevakning (WP11)

- 11.2 är implementerat men inte verifierat på GPU (se "Kräver GPU-maskin"); 11.4 är struken (beslut 0119). `docmirror-watch` i `gpu` beror fortfarande på att modelltjänsterna är friska vid start.
- Kostnaden för polling över SMB/NFS på stora träd är inte uppmätt.
- inotify på overlay är bara provat i containern med namngiven volym.
- **Inget lås mellan `watch` och `convert`.** Körs `convert` medan `watch` arbetar mot samma `DST` och `state` kan `docmirror check` se assets utan post tills nästa pass har städat (sett 2026-12-12 med `deploy/compose.yaml`). En exklusiv låsfil i `state_dir` (`std::fs::File::try_lock`) vore rättningen, men låsning genom Docker Desktops bind-monteringar på Windows och macOS är inte prövad. Tills vidare säger snabbstarten att bevakningen ska stoppas före `convert`.

## Leverans (beslut 0121)

- Avbilderna byggs bara för `linux/amd64`; arm64 kräver att `docling-rs-serve` finns för arm64 och att torch-hjulen i CPU-avbilderna låses även för aarch64.
- Paketen på ghcr.io kan bli privata vid första publiceringen; synligheten ändras för hand (arbetsflödet varnar).
- Den fristående stacken är provad med Docker Desktop på Windows och i GitHub Actions (Ubuntu), inte med Podman eller på macOS.
