# 0067 Validering av SVG och reserv

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP7; tidigare i `AGENTS.md`.

## Beslut

**Validering (`svg_validate`):** första `<svg` med ordgräns till första `</svg>` därefter (= `(?s)<svg\b.*?</svg>`), storlek ≤ `max_svg_bytes`, välformad XML med `quick-xml` (sluttaggar, dubbla attribut, bara fördefinierade entiteter och teckenreferenser som i ElementTree), exakt en rot med lokalt namn `svg`. Underkänt svar → **ett** omförsök med `retry_temperature` (0,3) → originalrastret med `status: vector_failed` och dokumentet `partial` ("N bild(er) kunde inte vektoriseras; originalrastret används"). 4xx från tjänsten räknas som underkänt svar; anslutningsfel, tidsgräns och 5xx ger reserven direkt.

## Motivering

Ogiltig SVG får aldrig hamna i `DST`.

## Konsekvenser

Se beslutet ovan.
