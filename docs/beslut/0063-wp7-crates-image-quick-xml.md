# 0063 Nya crates i WP7: image och quick-xml

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP7; tidigare i `AGENTS.md`.

## Beslut

**Nya crates:** `image` 0.25 (`default-features = false`, bara `png`, `jpeg` (zune-jpeg), `gif`, `bmp`, `webp`, `tiff`; ingen rayon), som står på riktlinjelistan: avkodning med EXIF-orientering (`ImageDecoder::orientation`), första GIF-rutan och Catmull-Rom-skalning (samma kubiska kärna som PIL:s BICUBIC). Alla kodekar är ren Rust (drar med sig `moxcms`/`pxfm`, också ren Rust), `tiff` 0.11 delas med WP5, och musl-bygget `FROM scratch` påverkas inte. Egen skalning och JPEG-avkodning hade varit mer kod utan vinst. `quick-xml` 0.42 (riktlinjelistan) för SVG-validering. Ingen regex- eller base64-crate: extraktionen och base64-kodningen är egen kod (cirka 20 rader vardera). Dev-profilen kompilerar `image`, `zune-jpeg`, `png` och deflate-cratarna med `opt-level = 3` (testerna skalar till 2048×2048).

## Motivering

Står på riktlinjelistan; egen skalning och avkodning hade varit mer kod.

## Konsekvenser

Se [crates/docmirror/docs/crates.md](../../crates/docmirror/docs/crates.md).
