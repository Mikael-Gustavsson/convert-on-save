# 0065 Förbehandling av bilder före SVG

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP7; tidigare i `AGENTS.md`.

## Beslut

**Förbehandling (`images::preprocess`)** som `infer_vllm.py`: EXIF-orientering, alfa mot vitt, `ImageOps.pad` till 2048×2048 med grått 127 (geometrin exakt som PIL inklusive Pythons avrundning till jämnt; även uppskalning), PNG, base64-data-URL. `PREPROCESS_VERSION` ingår i `svg_params`. Avkodning, klassificering och förbehandling körs i `spawn_blocking`.

## Motivering

Som referensklienten `infer_vllm.py`.

## Konsekvenser

Se beslutet ovan.
