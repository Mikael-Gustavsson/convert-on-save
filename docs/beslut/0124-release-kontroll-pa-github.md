# 0124 Release-kontrollen körs på GitHub

- **Datum:** 2026-12-12
- **Status:** Gällande. Ändrar hur [0090](0090-release-agenten.md) (release-agenten) och [0084](0084-release-check-skript.md) (release-kontrollen) används; skriptet är oförändrat. Kompletteras av [0125](0125-release-kontroll-med-byggcache.md) (avbilderna byggs med cache, `--prebuilt`).
- **Källa:** Användaren, efter release 0.1.2: kontrollerna ska köras på GitHub, inte hänga på att den som klonat repot kör dem lokalt före en release; en ändring som bara rör dokumentation ska inte fördröja releasen (2026-12-12).

## Bakgrund

Release-agenten körde `scripts/release-check.sh` på utvecklarens maskin (15–30 min) före varje tagg. Release 0.1.2 ändrade bara dokumentation, compose-filer och arbetsflöden, men väntade ändå på en full lokal körning. Kontrollen var också bara spårbar i release-anteckningarna.

## Beslut

- **`.github/workflows/release-check.yml`** kör `scripts/release-check.sh --watch` på `ubuntu-24.04` vid push till `main` och för hand (`workflow_dispatch`, valfri `ref`). `paths-ignore`: `docs/**`, `examples/**`, `**/*.md`, `.github/ISSUE_TEMPLATE/**`. Sammanfattningen skrivs till jobbsammanfattningen och laddas upp med loggarna som artefakten `release-check` (30 dagar). Stegen g–i (svg-worker-bygget, GPU, modellvikter) körs inte där.
- **`scripts/release-gate.sh [<commit>]`** godkänner en commit om `release-check.yml` har lyckats för den, eller för en förfader där skillnaden bara rör samma dokumentationssökvägar. En enda källa för regeln: både release-agenten (före taggen) och `release.yml` (första jobbet, före något publiceras) anropar skriptet.
- **Release-agenten** kör inte längre kontrollen lokalt. Saknas en grön körning startar den `release-check.yml` för HEAD och väntar in den. Release-anteckningarnas tabell kommer från GitHub-körningen.
- Lokalt används skriptet som förut före push och för stegen som kräver hårdvara (`--gpu`, `--cpu-models`, `--with-svg-worker`).

## Konsekvenser

- En release av en ren dokumentationsändring väntar inte på någon kontroll, om den senaste kodändringen redan är grön.
- Varje push till `main` med kodändringar kostar en körning på 20–40 min i Actions (`cancel-in-progress` per ref).
- `paths-ignore` i arbetsflödet och `case`-mönstret i `release-gate.sh` måste hållas lika.
- Löparen har begränsad disk; arbetsflödet frigör förinstallerade verktyg före körningen.
