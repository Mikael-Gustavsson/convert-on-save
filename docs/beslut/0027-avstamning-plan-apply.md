# 0027 Avstämning i plan och apply

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP3; tidigare i `AGENTS.md`.

## Beslut

**Avstämning** är uppdelad i `plan` (läser) och `apply` (tar bort temporärfiler, asset-filer utan post och tomma shard-kataloger). Dokument med saknad/ändrad `.md` eller saknat asset, `.md` utan post, assets utan referenser och främmande filer rapporteras till anroparen (WP4) och tas inte bort här.

## Motivering

Läsning och ändring hålls isär; pipelinen beslutar om borttagning.

## Konsekvenser

Se beslutet ovan.
