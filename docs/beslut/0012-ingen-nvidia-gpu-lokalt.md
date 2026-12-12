# 0012 Ingen NVIDIA-GPU på utvecklingsmaskinen

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Steg 0 (`docs/steg0-*.md`); tidigare i `AGENTS.md`.

## Beslut

**Ingen NVIDIA-GPU på utvecklingsmaskinen** (Intel Arc): `granite-vlm` och `svg-worker` definieras fullt ut men verifieras lokalt bara mot mockar. GPU-tester är `#[ignore]`. Steg 0 punkt 1, 2, 5 och 6 (GPU-delarna) är öppna till första körningen på GPU-maskin.

## Motivering

Utvecklingsmaskinen har Intel Arc.

## Konsekvenser

GPU-tester är `#[ignore]`; GPU-delarna verifieras mot mockar.
