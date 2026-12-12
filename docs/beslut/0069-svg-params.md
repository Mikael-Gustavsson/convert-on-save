# 0069 svg_params

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP7; tidigare i `AGENTS.md`.

## Beslut

**`svg_params`** = 16 första hextecken av SHA-256 över `model`, `model_repo` (ny nyckel, `baidu/Unlimited-SVG`; indexets `model` blir `<repo>@<revision>`), `model_revision`, `temperature`, `retry_temperature`, `max_tokens`, `max_svg_bytes`, prompten och förbehandlingsversionen. URL, tidsgräns och samtidighet ingår inte.

## Motivering

Avgör när en SVG ska genereras om.

## Konsekvenser

Se beslutet ovan.
