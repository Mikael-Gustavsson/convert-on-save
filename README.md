# docmirror

[![ci](https://github.com/Mikael-Gustavsson/convert-on-save/actions/workflows/ci.yml/badge.svg)](https://github.com/Mikael-Gustavsson/convert-on-save/actions/workflows/ci.yml)
[![release](https://img.shields.io/github/v/release/Mikael-Gustavsson/convert-on-save)](https://github.com/Mikael-Gustavsson/convert-on-save/releases/latest)

`docmirror` mirrors a directory of documents (for example a project directory on a file
server) to a directory with **one Markdown file per source file**. An LLM, or a human,
can then find and cite everything the project has produced with ordinary tools such as
`rg`, `grep`, `find` and `cat`. **No vector database and no RAG platform** are needed.
Text in PDFs, Office files, scanned pages, images, tables and diagrams becomes plain
searchable text, and every hit can be traced back to the original file and usually to
the page, slide or sheet.

> **Status:** PoC, version 0.1.2. Verified on CPU and against mocks. The GPU variant
> (vLLM) has not yet been run on a GPU by the project; [GPU users](docs/drift/gpu.md) can
> validate their own setup. See [Known limitations](#known-limitations).

## Getting started

All you need is Docker with compose v2 (Docker Desktop on Windows and macOS). You do
not need to clone the repository. Download the compose file, the settings and the demo
documents from the
[latest release](https://github.com/Mikael-Gustavsson/convert-on-save/releases/latest)
and start:

```sh
mkdir docmirror && cd docmirror
base=https://github.com/Mikael-Gustavsson/convert-on-save/releases/latest/download
curl -fLO $base/compose.yaml
curl -fL  $base/env.example -o .env
curl -fL  $base/docmirror-demo.tar.gz | tar xz        # creates ./demo
mkdir -p dst state
printf 'DOCMIRROR_UID=%s\nDOCMIRROR_GID=%s\n' "$(id -u)" "$(id -g)" >> .env   # Linux only

docker compose up -d                                  # mirrors ./demo to ./dst and watches
rg -n -i 'styrgrupp' dst --glob '*.md'                # search ("steering group")
```

Windows (PowerShell), your own documents, optional models and troubleshooting:
**[QUICKSTART](deploy/README.md)**. Have an NVIDIA GPU? Use `compose.gpu.yaml` instead:
**[running on a GPU](docs/drift/gpu.md)**.

The images are on ghcr.io (`linux/amd64`):
[`docmirror`](https://github.com/Mikael-Gustavsson/convert-on-save/pkgs/container/docmirror)
(about 17 MB, `FROM scratch`),
[`docmirror-granite-cpu`](https://github.com/Mikael-Gustavsson/convert-on-save/pkgs/container/docmirror-granite-cpu)
and [`docmirror-svg-cpu`](https://github.com/Mikael-Gustavsson/convert-on-save/pkgs/container/docmirror-svg-cpu).
Document conversion is done by
[`docling-rs-serve`](https://github.com/docling-project) (about 3 GB).

## What to expect

What a first run on real documents looks like, from a project's shared files to an answer
from an AI agent:

1. **Get the files onto a local disk.** docmirror reads a directory, not Teams,
   SharePoint or OneDrive. Copy or sync such files first
   ([how](deploy/README.md#documents-in-teams-sharepoint-or-onedrive)), and leave out
   large files it cannot read, such as raw data.
2. **Configure and start.** Set four paths in `.env` and run `docker compose up -d`. The
   default mode needs no model and no GPU.
3. **Let the first pass run.** On an ordinary laptop (8 cores, 32 GB RAM, Windows with
   Docker Desktop, no GPU), a project share of about 2,000 files, mostly Word and PDF,
   took **just over 2 hours**: about 16 files per minute on average, 8,600 pages in all.
   The pace is uneven, since short Word files are much faster than long PDFs and
   presentations with many images. You can search what is
   finished while the rest is converted, and later passes only convert what has changed.
4. **Expect some gaps.** In that run 90 % of the files were converted in full, 4 % in part
   and 6 % not at all. Old Office formats (`.doc`, `.xls`, `.ppt`), e-mail (`.msg`)
   and archives are searchable by file name only. A document where an image could not be
   read gets `status: "partial"`, but keeps its text.
5. **Ask an AI agent.** Give it the [example skill](#searching-with-an-ai-agent) and the
   path to `DST`. This is the kind of answer to expect, here written from the demo
   documents:

   > **What will the new monthly rent be?** SEK 18,400.
   > - `skannat-avtal.pdf`, page 1 (scanned): "Hyran höjs till 18 400 kronor per månad."
   >
   > **Who is the project manager?** Ylva Ängström.
   > - `Projektöversikt.pptx`, slide 3 (text in an image): "Projektledare Ylva Ängström"
   >
   > **Which consultancy cost was not budgeted?** SEK 342,000 to Öresundsgruppen.
   > - `budget.xlsx`, sheet "Utfall Q3": "Konsulttjänster Öresundsgruppen", 342000,
   >   "Ej budgeterat"

The answers are only as good as the documents. A real share also holds drafts, old
versions and documents that contradict each other, so ask for sources and dates, and
check the original before you rely on an answer. Word documents have no page numbers in
the mirror and are cited as a whole. The conversion is local, but a cloud-based agent
sends the text it reads to its provider: exclude sensitive directories first (see
[Permissions](#permissions)).

## How it works

![System overview: docmirror, docling, granite-vlm, svg-worker, networks and volumes](docs/diagrams/oversikt.svg)

- **`docmirror`** is a statically linked Rust binary in an empty image. It walks the
  source tree, sends each file to Docling over HTTP and writes Markdown, images and an
  index. All ML runs in separate containers, and the network between them is internal.
- **`docling`** converts the documents and reads text in images with OCR (Tesseract,
  Swedish).
- **Optional models**, on CPU or GPU: **Granite Docling V2** reads scanned pages, and
  **Unlimited-SVG** redraws diagrams as SVG with searchable text. Photos, and diagrams
  that do not become valid SVG, are kept as the original image with their OCR text.
- **Incremental and continuous:** `docmirror watch` mirrors changes within a minute.
  Unchanged files are not converted again, deleted sources are cleaned up, and a guard
  prevents mass deletion if the source disappears.

| Mode | Gives | Requires |
|---|---|---|
| Default | Text, tables, OCR in images and scans | No model |
| `vlm` | Scanned pages with layout (Granite 500M) | about 1 GiB RAM, 15–130 s per page |
| `svg` | Diagrams as SVG with text (Unlimited-SVG) | at least 16 GiB RAM, minutes per diagram |
| GPU | Both, seconds per page or diagram (vLLM) | NVIDIA GPU, about 24 GB for both models ([`compose.gpu.yaml`](docs/drift/gpu.md)) |

More: [docs/arkitektur.md](docs/arkitektur.md) (one diagram per subsystem).

## Output

![The output contract: the DST tree, one .md, _index.jsonl and the path from hit to original](docs/diagrams/utdata.svg)

Example (`presentationer/Projektöversikt.pptx.md`, abridged; the demo corpus is in
Swedish, and the Markdown labels follow it):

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

The names in the organisation chart exist only in the image; the OCR text makes them
searchable. The location of a hit is the **nearest marker above it** (`page=`, `slide=`
or `sheet=`), and the original is given in `source_url`. An LLM therefore cites a hit as
`<source_url> (slide 3)`. Files that cannot be converted still get a `.md` with an
explanation, so they show up when searching by file name.

```sh
rg -n -i 'styrgrupp' dst --glob '*.md'                                # 1. search
head -n 45 'dst/presentationer/Projektöversikt.pptx.md' | rg 'docmirror:loc' | tail -n 1   # 2. the location
rg -m1 '^source_url:' 'dst/presentationer/Projektöversikt.pptx.md'    # 3. the original
```

The format is a public interface and only changes with a bumped `schema`:
[docs/kontrakt/utdata.md](docs/kontrakt/utdata.md).

### Searching with an AI agent

[`examples/skills/docmirror-search`](examples/skills/docmirror-search/SKILL.md) is an
example [skill](https://docs.claude.com/en/docs/claude-code/skills) that teaches an agent
to search the mirror and to cite every finding against the original in `SRC`, with page,
slide or sheet. Copy the directory to `.claude/skills/` in your project (or
`~/.claude/skills/`) and tell the agent where `DST` is, or adapt the text to the
instruction format of your own agent.

## Permissions

`DST` must have **the same or narrower access than `SRC`**. The Markdown files contain
all text from the originals, and `_assets/` is shared between documents, so anyone who
can read `DST` can read all content in `SRC`. Use `exclude` in `config.toml` or a
`.docmirror-ignore` file for anything that should not be mirrored. The source tree is
mounted read-only and is never written to.

## Known limitations

- **Not yet run on an NVIDIA GPU by the project.** The GPU stack (`compose.gpu.yaml`) is
  verified against mocks, and both models have been run on CPU. The GPU memory figures
  are estimates. [Validate your setup](docs/drift/gpu.md#validate-your-setup) and
  [report the result](docs/drift/gpu.md#report-the-result).
- **Swedish in Granite Docling V2** is not covered by the model card. 500M read the test
  corpus's scanned contract verbatim, but nothing more has been tested. Standalone
  images therefore always go through OCR with Tesseract `swe`.
- **`linux/amd64` only.** On a Mac with Apple silicon the images run via Rosetta.
- **Do not run `convert` while `watch` is working** against the same `DST`. Stop the
  watcher first.
- **Windows and macOS directories produce no file events** in Docker Desktop, so the
  watcher polls (once a minute).
- Image classification (diagram or photo) is calibrated on synthetic images.

The full list: [docs/oppna-fragor.md](docs/oppna-fragor.md). Changes:
[CHANGELOG.md](CHANGELOG.md).

## Documentation

| About | Read |
|---|---|
| Getting started, your own documents, models, troubleshooting | [deploy/README.md](deploy/README.md) |
| Running on an NVIDIA GPU, validating the setup | [docs/drift/gpu.md](docs/drift/gpu.md) |
| Watching, one-off runs, state, signals | [docs/drift/bevakning.md](docs/drift/bevakning.md) |
| Settings and environment variables | [docs/drift/konfiguration.md](docs/drift/konfiguration.md), [config.toml](config.toml) |
| All compose profiles (GPU, CPU, remote, mock), measured times | [docs/drift/profiler.md](docs/drift/profiler.md), [docs/drift/kommandon.md](docs/drift/kommandon.md) |
| The output format | [docs/kontrakt/utdata.md](docs/kontrakt/utdata.md) |
| Searching and citing with an AI agent | [examples/skills/docmirror-search](examples/skills/docmirror-search/SKILL.md) |
| Architecture | [docs/arkitektur.md](docs/arkitektur.md) |
| Background and assignment | [landscape analysis](omvarldsanalys-ai-first-dokumentlager.md) and [specifikation.md](specifikation.md) (both in Swedish), [docs/PRD.md](docs/PRD.md) |
| Measured results | [docs/resultat.md](docs/resultat.md), [reports/](reports/) |
| Why things are the way they are | [docs/beslut/](docs/beslut/README.md) |

## Development

All building, testing and linting runs in containers; no local Rust or Python
installation is needed.

```sh
git clone https://github.com/Mikael-Gustavsson/convert-on-save.git && cd convert-on-save
git config --local core.hooksPath .githooks          # pre-commit: lint + test in a container
docker compose --profile dev run --rm test           # cargo test --locked
docker compose --profile cpu build docmirror-cpu     # run from source
```

Running from source, tests and integration tests:
[docs/utveckling/bygg-och-test.md](docs/utveckling/bygg-och-test.md). Release
(check script, release agent, publishing to ghcr.io):
[docs/utveckling/release.md](docs/utveckling/release.md). Instructions for agents:
[AGENTS.md](AGENTS.md).

## License

[MIT](LICENSE). The runtime image contains the license texts for all linked third-party
crates in `/licenses/THIRD-PARTY-LICENSES.txt`. Docling, vLLM, Granite Docling and
Unlimited-SVG run as separate images under their own licenses.
