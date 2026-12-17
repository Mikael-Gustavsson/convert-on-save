---
name: docmirror-search
description: Search a docmirror mirror (a DST tree with _index.jsonl and one .md per source file) and cite every finding against the original file in SRC, with page, slide or sheet. Use when answering questions from a project's documents, finding where something is stated, or citing sources from the mirror.
---

# Search a docmirror mirror and cite the originals

The mirror (`DST`) holds one Markdown file per original document in the source tree
(`SRC`), with the same directory structure: `SRC/avtal/x.pdf` → `DST/avtal/x.pdf.md`.
You search the mirror, but every claim you report is **cited against the original**:
its `source_url` plus the location (page, slide or sheet). The mirror is a means of
finding things; the original is the source.

Set `DST` below to the mirror's root (the directory that contains `_index.jsonl`;
`/dst` in the docmirror containers).

## Steps

### 1. Find the mirror and check that it is complete

```sh
ls "$DST/_index.jsonl"
grep -c '"type":"doc"' "$DST/_index.jsonl"     # documents in the index
find "$DST" -name '*.md' | wc -l               # documents on disk
```

If `_index.jsonl` is missing, you are not at the root of a mirror: look for it one or two
levels down, or ask for the path.

The two counts are equal when the mirror is at rest. If they differ, a conversion is
probably running (the index is written at checkpoints): search the `.md` files, not the
index, and say in the answer that documents may still be missing.

Done when you have the root and know whether the counts agree.

### 2. Search

Set a UTF-8 locale first, in **every** shell call that runs `grep` (the variable may not
survive to the next call). Without it `grep -i` silently misses hits where `å`, `ä`, `ö`
or other non-ASCII letters differ in case: `örebro` does not find `Örebro`.

```sh
export LC_ALL=C.UTF-8                          # or en_US.UTF-8
echo 'ÅÄÖ' | grep -ci 'åäö'                    # must print 1
```

Search the Markdown files, case-insensitive, with line numbers. `-o` with some context
keeps the output readable: a table row or a paragraph is one line and can be thousands of
characters long.

```sh
grep -rnoiE '.{0,120}styrgrupp.{0,120}' "$DST" --include='*.md'
grep -rnoiE '.{0,120}(hyra|hyran|hyres).{0,120}' "$DST" --include='*.md'  # several terms
grep -rliE 'budget' "$DST/ekonomi" --include='*.md'                       # one directory
find "$DST" -name '*.md' | grep -i 'protokoll'                            # by file name
```

`rg` is faster where it is installed (`rg -n -i -o '…' "$DST" --glob '*.md'`); a search
tool built into your agent works too. Never read "command not found" as "no hits".

Search in the **language of the documents**, not of the question: translate the terms,
and add synonyms, inflections and word stems (`hyr` matches `hyra`, `hyran`,
`månadshyran`). A project often mixes languages, so search in each of them
(`gallras|bevaras|retention`). Numbers may be written with spaces or other separators
(`18 400`, `18400`). Text from images, scans and diagrams is plain text in the `.md`, so
one search covers it all.

**Too many hits** usually means copies: templates, versions and per-recipient variants of
one document. Group the hits by their text to see what is actually different:

```sh
grep -rhoiE '.{0,80}ca 30 år.{0,80}' "$DST" --include='*.md' | sort | uniq -c | sort -rn
```

Then pick one document per distinct statement, in this order: signed or decided before
draft or template, newest `source_mtime` before older, and outside archive directories
(`Arkiv`, `old`) before inside. Never let a cut-off hit list decide: narrow the search
until you have seen every distinct statement.

**Look for what contradicts or qualifies the first answer**, such as a plan that says the
matter is undecided, or a later version with another figure. Search the document types
that would settle the question (agreement, plan, decision, application) by file name too.

Done when every term of the question has been searched with its variants, and you have
either the distinct statements to locate or a list of the searches that found nothing.

### 3. Locate every hit

The location of a hit on line *n* is the **nearest marker above** line *n*:

```sh
f="$DST/avtal/skannat-avtal.pdf.md"; n=42
awk -v n="$n" 'NR<=n && /<!-- docmirror:loc /{m=$0} NR==n{print m; exit}' "$f"
sed -n "$((n-5)),$((n+5))p" "$f"                                # the context
```

| Marker | Cite as |
|---|---|
| `<!-- docmirror:loc page=3 -->` | page 3 (PDF, scanned pages, TIFF) |
| `<!-- docmirror:loc slide=7 -->` | slide 7 (PowerPoint) |
| `<!-- docmirror:loc sheet="Budget 2025" -->` | sheet "Budget 2025" (Excel) |
| `<!-- docmirror:loc part="bilaga.pdf" -->` | the part `bilaga.pdf` |
| none above the hit, or the hit is in the front matter | the whole document (Word, HTML, text files and single images have no markers; a hit in the front matter is the file name or title, not the content) |

A hit between `<!-- docmirror:image-text <id> -->` and `<!-- /docmirror:image-text -->`
is text **in an image** on that page or slide (OCR, or the text of a diagram); say so
when you cite it. The image itself is the link just above the block
(`../_assets/…/<id>.svg` or `.png`).
OCR of small or handwritten text can be garbled: open the image and check before you rely
on a figure or a name from it.

In a table, the column names are in the first rows below the sheet's marker or the heading
(sometimes a group heading first, then the names); read them before you interpret a cell.

Done when every hit you will use has a location, or is known to have none.

### 4. Read the document's header

The file starts with YAML front matter and the source line. Print only the fields you
need; the list of `assets` can be long:

```sh
sed '/^> Källa:/q' "$f" | grep -E '^(source_url|source_path|title|status|status_reason|source_mtime|route):'
```

| Field | Use |
|---|---|
| `source_url` | The link to the original. Cite this. |
| `source_path` | The original's path relative to `SRC`. Use it when `source_url` is only a path. |
| `title` | The document's title, if any. |
| `status` | `ok`: complete. `partial`: some pages or images failed; text may be missing. `unsupported`, `failed`: the content was not converted; only the file name is searchable. |
| `status_reason` | Why, for anything but `ok`. |
| `source_mtime`, `converted_at` | When the original was last changed and when it was mirrored. |
| `route` | `vlm`: scanned pages read by a vision model; quotes may differ slightly from the original. |

The source line (`> Källa: … · 12 sidor · ändrad … · konverterad …`) repeats the link,
the page count and the dates in Swedish. Use `source_path` from the front matter, never
the `.md` file name: a name collision adds `~<id>` before `.md`.

Done when you know `source_url` and `status` for every document you will cite.

### 5. Report

Answer the question first, then cite each claim:

```markdown
The new monthly rent is SEK 18,400 according to the supplementary agreement.

Sources:
- [skannat-avtal.pdf](file://filserver.example/projekt/avtal/skannat-avtal.pdf), page 1:
  "Hyran höjs till 18 400 kronor per månad." ("The rent is raised to SEK 18,400 per
  month."; scanned page, read by a vision model)
```

- **Cite the original**: the link is `source_url`, the text is the file name, followed
  by the location from step 3. The `DST` path may be added for the reader's convenience,
  never as the source.
- **Quote verbatim** from the `.md`, in the original language, short enough to verify;
  translate after the quote when the answer's language differs.
- Mark text found in an image (step 3) and documents that are not `ok` (step 4).
- When sources disagree, cite both and compare `source_mtime`. Say so when the only source
  is a draft, a template or in an archive directory.
- For identical copies, cite one and mention that there are more.
- If the mirror was incomplete in step 1, say so.
- **Nothing found**: say which terms you searched, and that the mirror only contains what
  was converted. Excluded directories, hidden and temporary files are not mirrored, and
  `unsupported` or `failed` documents are searchable by name only
  (`grep -rlE '^status: "(unsupported|failed)"' "$DST" --include='*.md'`). Absence in the mirror
  is not proof of absence in `SRC`.

Done when every claim in the answer has a citation with `source_url` and a location (or
"whole document"), and every caveat from steps 1, 3 and 4 is stated.

## Reference

- `_index.jsonl` has one JSON entry per line: `meta` (schema version), `doc` (per
  document: `source_path`, `source_url`, `md`, `filetype`, `status`, `pages`/`slides`/
  `sheets`, `assets`) and `asset` (per image). It holds metadata only, never text; use it
  to list documents by type or status:
  `grep '"type":"doc"' "$DST/_index.jsonl" | grep '"status":"partial"'`.
- Images live in `$DST/_assets/<two characters>/<id>.svg|png|jpg`. To find the documents
  that use an image: `grep -rl '<id>' "$DST" --include='*.md'`.
- The format is defined by the output contract:
  <https://github.com/Mikael-Gustavsson/convert-on-save/blob/main/docs/kontrakt/utdata.md>.
