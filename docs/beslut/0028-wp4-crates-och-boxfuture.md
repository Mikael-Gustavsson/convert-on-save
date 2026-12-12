# 0028 Nya crates i WP4 och BoxFuture i stället för async-trait

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP4; tidigare i `AGENTS.md`.

## Beslut

**Nya crates:** `tokio` (bara `rt`, `rt-multi-thread`; WP5 lägger till det reqwest behöver), `globset` (utan standardfunktioner) för `exclude`/temp-mönster, `yaml-rust2` **bara som dev-beroende** (tolkar frontmatter i testerna; frontmatter skrivs för hand). `tracing-subscriber` fick funktionen `registry` (två lager: stdout + körlogg). Ingen `async-trait`: traits returnerar `BoxFuture` (`Pin<Box<dyn Future + Send>>`), implementationer skriver `Box::pin(async move { … })`. Ingen `image` ännu: dimensioner för PNG/JPEG/GIF/WebP/TIFF/BMP läses ur filhuvudet med egen kod; `image` behövs först för klassificeringen i WP7.

## Motivering

Minimalt med beroenden.

## Konsekvenser

Se [crates/docmirror/docs/crates.md](../../crates/docmirror/docs/crates.md).
