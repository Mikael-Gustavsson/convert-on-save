# 0118 Ingen nattlig timer som driftform

- **Datum:** 2026-12-12
- **Status:** Gällande
- **Källa:** Beslut av användaren 2026-12-12; kompletterar [0114](0114-watch-ersatter-nattlig-timer.md).

## Beslut

`docmirror watch` är den enda driftformen. Nattlig körning av `convert` med en timer på värden (systemd-timer, Windows Schemaläggaren) dokumenteras och stöds inte längre. `docmirror convert` finns kvar för engångskörningar: första fyllningen, `--prune` efter att spärren mot massborttagning slagit till, `--force` och release-kontrollen.

## Motivering

`watch` gör redan allt timern gjorde, inklusive den nattliga fulla avstämningen med SHA-256 ([0114](0114-watch-ersatter-nattlig-timer.md)), och har dessutom spärr mot massborttagning ([0116](0116-massborttagningsparr.md)) och hälsokontroll ([0117](0117-watch-drift.md)). Två driftformer betyder två sätt att felsöka och risk att båda körs mot samma `DST` och `state`.

## Konsekvenser

- README:s avsnitt "Alternativ: nattlig körning" (systemd-enheter och Schemaläggaren) är ersatt av ett kort avsnitt om engångskörning.
- Användarberättelse 3 i `docs/PRD.md` och ändringslistan i `specifikation.md` (WP11) gäller `watch` i stället för en nattlig `convert`.
- `convert` och dess slutkoder ([0038](0038-slutkoder-convert.md)) är oförändrade.
