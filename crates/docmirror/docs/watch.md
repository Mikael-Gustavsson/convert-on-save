# `watch` (bevakning)

Syfte: hur `docmirror watch SRC DST` håller `DST` aktuellt som långlivad tjänst (modulen `watch`).

- **Loop** runt `pipeline::run_until`. Polling fungerar överallt; inotify bara där monteringen stöder det (`watch::mountinfo`) ([0112](../../../docs/beslut/0112-watch-inotify-per-montering.md)).
- **Händelser** läses med craten `inotify` i en egen tråd, rekursivt, med crawlerns filter ([0113](../../../docs/beslut/0113-inotify-crate.md)).
- **Schemaläggaren** (`watch::scheduler`) är en ren tillståndsmaskin: polltidur, debounce, sammanslagning, uppskjutna filer (`settle_secs`) ([0115](../../../docs/beslut/0115-watch-schemalaggare.md)).
- **Full avstämning** med SHA-256 vid `full_reconcile_at` (tidszon ur `TZ`, `watch::tz`) eller var `full_reconcile_interval_secs` ([0114](../../../docs/beslut/0114-watch-ersatter-nattlig-timer.md)).
- **Spärr mot massborttagning** (`pipeline::DeleteGuard`) ([0116](../../../docs/beslut/0116-massborttagningsparr.md)).
- **Drift:** statusrad per pass, daglig logg, `watch-status.json` (`watch::status`), `healthcheck --watch`, slutkoder ([0117](../../../docs/beslut/0117-watch-drift.md)).

Nycklar i `[watch]` och hälsokontrollen: [docs/drift/konfiguration.md](../../../docs/drift/konfiguration.md). Levande test: [docs/utveckling/integrationstester.md](../../../docs/utveckling/integrationstester.md). Mätningar: [docs/resultat.md](../../../docs/resultat.md).
