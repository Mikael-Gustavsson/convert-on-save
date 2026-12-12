# docmirror: getting started

`docmirror` mirrors a directory of documents (PDF, Word, PowerPoint, Excel, HTML, images,
scanned pages) to a directory with **one Markdown file per source file**. You and your
LLM can then search everything with `rg`, `grep` and `cat`, and every hit points back to
the original file and the page, slide or sheet.

All you need is **Docker** with compose v2 (Docker Desktop on Windows and macOS, Docker
Engine on Linux), about 4 GB of disk and internet access the first time. You do not need
to clone the repository.

## 1. Download the compose file, the settings and the demo documents

Linux and macOS:

```sh
mkdir docmirror && cd docmirror
base=https://github.com/Mikael-Gustavsson/convert-on-save/releases/latest/download
curl -fLO $base/compose.yaml
curl -fL  $base/env.example -o .env
curl -fL  $base/docmirror-demo.tar.gz | tar xz        # creates ./demo
mkdir -p dst state
# Linux only: run as your own user
printf 'DOCMIRROR_UID=%s\nDOCMIRROR_GID=%s\n' "$(id -u)" "$(id -g)" >> .env
```

Windows (PowerShell):

```powershell
mkdir docmirror; cd docmirror
$base = "https://github.com/Mikael-Gustavsson/convert-on-save/releases/latest/download"
curl.exe -fLO "$base/compose.yaml"
curl.exe -fL "$base/env.example" -o .env
curl.exe -fLO "$base/docmirror-demo.tar.gz"; tar xzf docmirror-demo.tar.gz
mkdir dst, state
```

## 2. Start

```sh
docker compose up -d
```

The first time, the images are downloaded (about 3 GB, mostly Docling). Then `docmirror`
mirrors `./demo` to `./dst` and keeps watching the directory: if you change, add or
delete a file, it shows up in `./dst` within a minute.

```sh
docker compose ps                    # both services "healthy"
docker compose logs -f docmirror     # "watch pass finished" when a pass is done
```

## 3. Search

The demo documents are in Swedish; `styrgrupp` means "steering group".

```sh
rg -n -i 'styrgrupp' dst --glob '*.md'      # without ripgrep: grep -rni styrgrupp dst
```

The hit in `dst/presentationer/Projektöversikt.pptx.md` comes from the text in an
**image** of an organisation chart. The line `<!-- docmirror:loc slide=3 -->` nearest
above the hit gives the slide in the presentation, and `source_url` in the file's header
points to the original. More about the format:
[the output contract](https://github.com/Mikael-Gustavsson/convert-on-save/blob/main/docs/kontrakt/utdata.md).

## 4. Use your own documents

Edit `.env` and restart:

```sh
SRC_PATH=/srv/projekt          # Windows: D:/projekt (forward slashes)
DST_PATH=/srv/projekt-md       # a new empty directory
STATE_PATH=/srv/projekt-state  # a new empty directory per DST
SOURCE_URL_BASE=file://filserver.example/projekt/
```

```sh
docker compose up -d
```

`SRC_PATH` is mounted read-only and is never written to. `DST_PATH` contains all text
from `SRC_PATH`, so it must not be more accessible than the source. Exclude directories
with an empty `.docmirror-ignore` file.

## 5. Scanned pages and diagrams (optional)

Without models, Docling reads text, tables and (with OCR) text in images. Two models can
be added, both on CPU:

| Mode | What it gives | Requirements |
|---|---|---|
| Default | Text, tables, OCR (Tesseract, Swedish) | No model |
| `vlm` | Granite Docling V2 reads scanned pages with layout | about 1 GiB RAM, 15–130 s per page, 1.1 GB of weights (about 6 min to download) |
| `svg` | Unlimited-SVG redraws diagrams as SVG with searchable text | at least 16 GiB RAM, minutes per diagram, about 6 GB of weights |

Choose the mode in `.env` (ready-made blocks are in the file), download the weights once
and restart:

```sh
docker compose --profile fetch-models run --rm fetch-models
docker compose up -d
```

## Running on an NVIDIA GPU

With an NVIDIA GPU, both models run on it and take seconds instead of minutes. Download
`compose.gpu.yaml` (save it as `compose.yaml`) and `env.gpu.example` (as `.env`) from the
release instead, and follow
[running on a GPU](https://github.com/Mikael-Gustavsson/convert-on-save/blob/main/docs/drift/gpu.md)
(`GPU.md` in the release), which also shows how to validate the setup.

## Everyday commands

```sh
docker compose stop docmirror                            # stop the watcher first
docker compose run --rm docmirror convert /src /dst      # one-off run
docker compose run --rm docmirror convert /src /dst --force   # rewrite everything
docker compose run --rm --no-deps docmirror check /dst   # check DST
docker compose up -d                                     # start the watcher again
docker compose down                                      # stop everything; dst and state remain
```

Never run `convert` while the watcher is running against the same `DST`.

## Troubleshooting

- **`bind source path does not exist`**: `SRC_PATH` does not exist. Check the path in
  `.env`.
- **`Permission denied` in the log (Linux)**: set `DOCMIRROR_UID`/`DOCMIRROR_GID`
  (step 1) or make `dst` and `state` writable for the user.
- **Git Bash on Windows**: set `MSYS_NO_PATHCONV=1`, otherwise `/src` and `/dst` are
  rewritten to Windows paths.
- **Slow watching on Windows drives**: Docker Desktop delivers no file events from
  Windows directories, so the watcher polls (once a minute, about 1 minute per 20,000
  files).
- **Mac with Apple silicon**: the images are built only for amd64 and run via Rosetta.
  It works, but more slowly.

More: [README](https://github.com/Mikael-Gustavsson/convert-on-save#readme),
[operations and watching](https://github.com/Mikael-Gustavsson/convert-on-save/blob/main/docs/drift/bevakning.md),
[known limitations](https://github.com/Mikael-Gustavsson/convert-on-save/blob/main/docs/oppna-fragor.md).
