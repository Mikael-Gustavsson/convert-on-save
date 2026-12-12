# 0044 Felkartläggning från Docling

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP5; tidigare i `AGENTS.md`.

## Beslut

**Felkartläggning:** `rs` 415/422 → `unsupported` med Doclings orsak; 400/413/500 → `failed` (försöks igen nästa körning). `py`: 415 och `status: skipped` → `unsupported`, 422 (FastAPI-validering) och `status: failure` → `failed`. `X-Docling-Status: partial_success`/`status: partial_success` → `partial` med `X-Docling-Errors` som orsak. Ett batchsvar `{"results":[…]}` (arkiv) → `unsupported`; arkiv routas ändå till `unsupported` innan Docling anropas.

## Motivering

Avvisade format ska inte försökas varje körning; tillfälliga fel ska försökas igen.

## Konsekvenser

Se beslutet ovan.
