# docmirror

[![ci](https://github.com/Mikael-Gustavsson/convert-on-save/actions/workflows/ci.yml/badge.svg)](https://github.com/Mikael-Gustavsson/convert-on-save/actions/workflows/ci.yml)
[![release](https://img.shields.io/github/v/release/Mikael-Gustavsson/convert-on-save)](https://github.com/Mikael-Gustavsson/convert-on-save/releases/latest)

`docmirror` speglar en katalog med dokument (till exempel en projektkatalog på en
filserver) till en katalog med **en Markdown-fil per källfil**. En LLM, eller en
människa, kan sedan hitta och citera allt projektet har producerat med vanliga verktyg
som `rg`, `grep`, `find` och `cat`. Det behövs **ingen vektordatabas och ingen
RAG-plattform**. Text i PDF, Office-filer, skannade sidor, bilder, tabeller och diagram
blir vanlig sökbar text, och varje träff kan härledas till originalfilen och oftast till
sida, bild eller blad.

> **Status:** PoC, version 0.1.1. Verifierad på CPU och mot mockar. GPU-varianten
> (vLLM) är definierad men inte körd på GPU; se [Kända begränsningar](#kända-begränsningar).

## Kom igång

Du behöver bara Docker med compose v2 (Docker Desktop på Windows och macOS). Du behöver
inte klona repot. Hämta compose-filen, inställningarna och demodokumenten från den
[senaste releasen](https://github.com/Mikael-Gustavsson/convert-on-save/releases/latest)
och starta:

```sh
mkdir docmirror && cd docmirror
base=https://github.com/Mikael-Gustavsson/convert-on-save/releases/latest/download
curl -fLO $base/compose.yaml
curl -fL  $base/env.example -o .env
curl -fL  $base/docmirror-demo.tar.gz | tar xz        # skapar ./demo
mkdir -p dst state
printf 'DOCMIRROR_UID=%s\nDOCMIRROR_GID=%s\n' "$(id -u)" "$(id -g)" >> .env   # bara Linux

docker compose up -d                                  # speglar ./demo till ./dst och bevakar
rg -n -i 'styrgrupp' dst --glob '*.md'                # sök
```

Windows (PowerShell), egna dokument, valfria modeller och felsökning:
**[QUICKSTART](deploy/README.md)**.

Avbilderna ligger på ghcr.io (`linux/amd64`):
[`docmirror`](https://github.com/Mikael-Gustavsson/convert-on-save/pkgs/container/docmirror)
(cirka 17 MB, `FROM scratch`),
[`docmirror-granite-cpu`](https://github.com/Mikael-Gustavsson/convert-on-save/pkgs/container/docmirror-granite-cpu)
och [`docmirror-svg-cpu`](https://github.com/Mikael-Gustavsson/convert-on-save/pkgs/container/docmirror-svg-cpu).
Dokumentkonverteringen görs av
[`docling-rs-serve`](https://github.com/docling-project) (cirka 3 GB).

## Hur det fungerar

![Systemöversikt: docmirror, docling, granite-vlm, svg-worker, nätverk och volymer](docs/diagrams/oversikt.svg)

- **`docmirror`** är en statiskt länkad Rust-binär i en tom avbild. Den går igenom
  källträdet, skickar varje fil till Docling över HTTP och skriver Markdown, bilder och
  ett index. All ML körs i egna containrar, och nätverket mellan dem är internt.
- **`docling`** konverterar dokumenten och läser text i bilder med OCR (Tesseract,
  svenska).
- **Valfria modeller**, på CPU eller GPU: **Granite Docling V2** läser skannade sidor,
  och **Unlimited-SVG** ritar om diagram som SVG med sökbar text. Foton och diagram som
  inte blir giltig SVG sparas som originalbild med sin OCR-text.
- **Inkrementellt och löpande:** `docmirror watch` speglar ändringar inom en minut.
  Oförändrade filer konverteras inte igen, borttagna källor städas, och en spärr hindrar
  massborttagning om källan försvinner.

| Läge | Ger | Kräver |
|---|---|---|
| Standard | Text, tabeller, OCR i bilder och skannat | Ingen modell |
| `vlm` | Skannade sidor med layout (Granite 500M) | cirka 1 GiB RAM, 15–130 s per sida |
| `svg` | Diagram som SVG med text (Unlimited-SVG) | minst 16 GiB RAM, minuter per diagram |
| GPU | Båda, snabbt (vLLM) | NVIDIA-GPU, klon av repot ([profiler](docs/drift/profiler.md)) |

Mer: [docs/arkitektur.md](docs/arkitektur.md) (en bild per delsystem).

## Utdata

![Utdatakontraktet: DST-trädet, en .md, _index.jsonl och vägen från träff till original](docs/diagrams/utdata.svg)

Exempel (`presentationer/Projektöversikt.pptx.md`, förkortat):

````markdown
---
source_path: "presentationer/Projektöversikt.pptx"
source_url: "file://filserver.example/projekt/presentationer/Projekt%C3%B6versikt.pptx"
filetype: "pptx"
title: "Projektöversikt Norrsken"
slides: 5
status: "ok"
…
---

> Källa: [Projektöversikt.pptx](<file://filserver.example/projekt/presentationer/Projekt%C3%B6versikt.pptx>) · PPTX · 5 bilder · ändrad 2026-12-10 · konverterad 2026-12-10

<!-- docmirror:loc slide=3 -->

# Organisation

![Bild 1](../_assets/qx/qx2hjajcckk8r0yhrje0d1rwzg.png)
<!-- docmirror:image-text qx2hjajcckk8r0yhrje0d1rwzg -->
Styrgrupp
Projektledare Ylva Ängström
Arbetsgrupp IT | Arbetsgrupp Juridik | Referensgrupp Brukare
<!-- /docmirror:image-text -->
````

Namnen i organisationsschemat finns bara i bilden; OCR-texten gör dem sökbara. Läget för
en träff är **närmaste markör ovanför** (`page=`, `slide=` eller `sheet=`), och
originalet står i `source_url`. En LLM citerar alltså en träff som
`<source_url> (bild 3)`. Filer som inte kan konverteras får ändå en `.md` med förklaring,
så att de syns vid sökning på filnamn.

```sh
rg -n -i 'styrgrupp' dst --glob '*.md'                                # 1. sök
head -n 45 'dst/presentationer/Projektöversikt.pptx.md' | rg 'docmirror:loc' | tail -n 1   # 2. läget
rg -m1 '^source_url:' 'dst/presentationer/Projektöversikt.pptx.md'    # 3. originalet
```

Formatet är ett publikt gränssnitt och ändras bara med höjt `schema`:
[docs/kontrakt/utdata.md](docs/kontrakt/utdata.md).

## Behörigheter

`DST` ska ha **samma eller snävare åtkomst än `SRC`**. Markdown-filerna innehåller all
text ur originalen, och `_assets/` delas mellan dokument, så den som kan läsa `DST` kan läsa
allt innehåll i `SRC`. Använd `exclude` i `config.toml` eller en fil `.docmirror-ignore`
för det som inte ska speglas. Källträdet monteras skrivskyddat och skrivs aldrig.

## Kända begränsningar

- **Ingen körning på NVIDIA-GPU ännu.** GPU-tjänsterna (`granite-vlm`, `svg-worker`) är
  definierade och byggda men bara verifierade mot mockar. På CPU är båda modellerna
  körda.
- **Svenska i Granite Docling V2** finns inte i modellkortet. 500M läste testkorpusens
  skannade avtal ordagrant, men mer är inte prövat. Fristående bilder går därför alltid
  genom OCR med Tesseract `swe`.
- **Bara `linux/amd64`.** På Mac med Apple-processor körs avbilderna via Rosetta.
- **Kör inte `convert` medan `watch` arbetar** mot samma `DST`. Stoppa bevakningen först.
- **Windows- och macOS-kataloger ger inga filhändelser** i Docker Desktop, så bevakningen
  pollar (en gång i minuten).
- Bildklassificeringen (diagram eller foto) är kalibrerad på syntetiska bilder.

Hela listan: [docs/oppna-fragor.md](docs/oppna-fragor.md). Ändringar:
[CHANGELOG.md](CHANGELOG.md).

## Dokumentation

| Om | Läs |
|---|---|
| Kom igång, egna dokument, modeller, felsökning | [deploy/README.md](deploy/README.md) |
| Bevakning, engångskörning, state, signaler | [docs/drift/bevakning.md](docs/drift/bevakning.md) |
| Inställningar och miljövariabler | [docs/drift/konfiguration.md](docs/drift/konfiguration.md), [config.toml](config.toml) |
| Alla compose-profiler (GPU, CPU, fjärr, mock), uppmätta tider | [docs/drift/profiler.md](docs/drift/profiler.md), [docs/drift/kommandon.md](docs/drift/kommandon.md) |
| Utdataformatet | [docs/kontrakt/utdata.md](docs/kontrakt/utdata.md) |
| Arkitektur | [docs/arkitektur.md](docs/arkitektur.md) |
| Bakgrund och uppdrag | [omvärldsanalysen](omvarldsanalys-ai-first-dokumentlager.md), [specifikation.md](specifikation.md), [docs/PRD.md](docs/PRD.md) |
| Uppmätta resultat | [docs/resultat.md](docs/resultat.md), [reports/](reports/) |
| Varför något är som det är | [docs/beslut/](docs/beslut/README.md) |

## Utveckling

Allt bygge, test och lint körs i containrar; det behövs ingen lokal Rust- eller
Python-installation.

```sh
git clone https://github.com/Mikael-Gustavsson/convert-on-save.git && cd convert-on-save
git config --local core.hooksPath .githooks          # pre-commit: lint + test i container
docker compose --profile dev run --rm test           # cargo test --locked
docker compose --profile cpu build docmirror-cpu     # köra från källkod
```

Köra från källkod, tester och integrationstester:
[docs/utveckling/bygg-och-test.md](docs/utveckling/bygg-och-test.md). Release
(kontrollskript, release-agent, publicering till ghcr.io):
[docs/utveckling/release.md](docs/utveckling/release.md). Instruktioner för agenter:
[AGENTS.md](AGENTS.md).

## Licens

[MIT](LICENSE). Runtime-avbilden innehåller licenstexterna för alla inlänkade
tredjepartscrates i `/licenses/THIRD-PARTY-LICENSES.txt`. Docling, vLLM, Granite Docling
och Unlimited-SVG körs som separata avbilder under sina egna licenser.
