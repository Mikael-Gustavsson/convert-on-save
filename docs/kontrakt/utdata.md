# Output contract for `DST`

Purpose: the invariants that must never be broken. The format is the public interface towards the search skill ([example](../../examples/skills/docmirror-search/SKILL.md)); a change to the markers, the source line or the front matter fields it uses must also be made there.

The format of the source line, location markers, image-text block and index is a **public interface** towards the search skill. It may only be changed with a version bump of `schema` in the `_meta` entry in `_index.jsonl`.

1. **The source tree is never written.** `/src` is mounted `:ro`.
2. **`DST` contains only** `_index.jsonl` in the root, image files under `_assets/<first two characters of id>/<id>.<ext>`, `.md` files in the mirrored tree, and directories. No logs, manifests, leftover temporary files or image files outside `_assets/`.
3. **One `.md` per source file**, named `<original name incl. extension>.md`, in a mirrored directory structure. Files that cannot be converted also get a `.md` (front matter, source line, explanation). Excluded files (`exclude`, `.docmirror-ignore`) get no `.md` and no index entry, and earlier output for them is removed.
4. **Reserved names** in the `DST` root: `_index.jsonl`, `_assets/`. If they exist in the `SRC` root, the run is aborted before anything is written.
5. **Paths are normalized to NFC.** Collision after NFC or (with `case_insensitive_target = true`) case-insensitive comparison: the second in sorted order gets `~<first 6 characters of the document's id>` before `.md`. The collision is logged and visible in the index.
6. **Front matter** (YAML) first in each `.md`: document id, `source_path` (exactly as on disk), `source_url`, file type, number of pages/slides/sheets, size, mtime, SHA-256, `route` (`native`/`vlm`), Docling backend, model and tool versions, `converted_at`, `status` (`ok`/`partial`/`unsupported`/`failed`), asset ids in document order.
7. **Source line** directly after the front matter, URL-encoded link (the text is emitted in Swedish: "Källa" = source, "sidor" = pages, "ändrad" = modified, "konverterad" = converted):
   `> Källa: [avtal-2024.pdf](<source_url>) · PDF · 12 sidor · ändrad 2026-11-02 · konverterad 2026-12-10`
   `source_url` = `source_url_base` + `source_path`; if the base is missing, `source_path` is used and a warning is logged.
8. **Location markers** on their own line: `<!-- docmirror:loc page=3 -->`, `<!-- docmirror:loc slide=7 -->`, `<!-- docmirror:loc sheet="Budget 2025" -->`, `<!-- docmirror:loc part="bilaga.pdf" -->`. PDF/scanned/multi-page TIFF: `page=`; PPTX: `slide=`; XLSX: `sheet=`; DOCX and HTML: no page markers. **Rule for the consumer: the location of a hit on line *n* is the nearest marker above line *n*.**
9. **Image links are relative** (`../_assets/3f/3fq7….svg`) and are followed by the image's text, if any:
   ```
   <!-- docmirror:image-text <id> -->
   …text…
   <!-- /docmirror:image-text -->
   ```
10. **IDs**: 128 random bits (CSPRNG), 26 characters lowercase Crockford base32. Assigned once and reused; never derived from path or content.
11. **`_index.jsonl`**: one JSON entry per line with `key` and `type` (`meta`, `doc`, `asset`), sorted on `type` and then `key`. Metadata only, never extracted text. The single source of truth for what is published. Rewritten atomically (temporary file in the same directory + rename) at checkpoints and at the end of the run; changes in between go to an append-only journal in `/state`.
12. **Every asset id** that any `.md` refers to exists both as a file and as an `asset` entry; every `doc` entry points to an existing `.md`.
13. **Temporary files** are written in the target file's directory with the prefix `.docmirror-tmp-` and cleaned up at start.
14. **SVG** gets `<metadata>` with asset id and `docmirror` version, but never the source. Raster images are left byte-for-byte untouched.
15. **Access:** `DST` must have the same or narrower access than `SRC` (assets are shared between documents).

## Changes and checks

- A format change requires a raised `schema` in the `_meta` entry and a new decision in [docs/beslut/](../beslut/README.md).
- In the code the invariants are checked by `invariants::check(dst)` (tests and release check). Against an existing `DST`: `docmirror check` ([docs/drift/kommandon.md](../drift/kommandon.md)).
- Details that belong to the contract: the source line's format [0035](../beslut/0035-kallradens-format.md), link encoding [0025](../beslut/0025-lankkodning.md), collisions [0024](../beslut/0024-kollisioner-i-malsokvagar.md), id encoding [0023](../beslut/0023-id-kodning.md), sort order [0022](../beslut/0022-index-sorteringsordning.md), locations per format [0049](../beslut/0049-lagen-och-antal.md), images that are not stored [0036](../beslut/0036-bilder-som-inte-lagras.md), SVG metadata [0068](../beslut/0068-svg-metadata.md), marker-like text [0104](../beslut/0104-review-13-markorlik-text.md), extra fields in front matter [0037](../beslut/0037-frontmatter-extra-falt.md), metadata only in the index [0003](../beslut/0003-index-bara-metadata.md).
