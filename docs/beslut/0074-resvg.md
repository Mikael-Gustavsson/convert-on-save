# 0074 Ny crate resvg

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP8; tidigare i `AGENTS.md`.

## Beslut

**Ny crate:** `resvg` 0.51 (riktlinjelistan), `default-features = false` med bara `text` och `system-fonts`: ren Rust (tiny-skia, usvg, fontdb, harfrust, skrifa), delar `png` 0.18 med övriga, inga rasterbilder i SVG och ingen svgz. Musl-bygget `FROM scratch` påverkas inte (runtime-avbilden 16,2 MB mot tidigare 11,3 MB, statisk enligt `file`). Avbilden har inga typsnitt, så `<text>` syns inte i de renderade PNG:erna där; rapporten säger det (`fontdb` hittar 0 typsnitt). Inga andra nya crates.

## Motivering

Rendering av SVG till PNG för rapporten.

## Konsekvenser

Inga typsnitt i avbilden, så `<text>` syns inte.
