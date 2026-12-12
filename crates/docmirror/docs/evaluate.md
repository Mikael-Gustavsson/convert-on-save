# `evaluate` (utvärdering)

Syfte: hur `docmirror evaluate SRC DST` kör `convert` och skriver en rapport (modulen `evaluate`).

- **CLI** och var frågorna och rapporten hamnar ([0075](../../../docs/beslut/0075-evaluate-cli.md), [0088](../../../docs/beslut/0088-evaluate-report-label.md)).
- **Kombinationer** backend × modell, en underkatalog per kombination när de är flera ([0076](../../../docs/beslut/0076-evaluate-kombinationer.md)).
- **Tider** per dokument ur `Summary::documents` ([0077](../../../docs/beslut/0077-evaluate-tider.md)).
- **Originalraster** sida vid sida med renderad SVG (`Recorder`, `resvg`) ([0078](../../../docs/beslut/0078-evaluate-originalraster.md), [0074](../../../docs/beslut/0074-resvg.md)).
- **Sök- och spårbarhetstestet** (`evaluate::questions`), samma implementation som testerna ([0079](../../../docs/beslut/0079-sok-och-sparbarhetstest.md)).
- **Bildtext som `<text>`** i SVG ([0080](../../../docs/beslut/0080-bildtext-som-svg-text.md)) och övrig **statistik** ur `DST` ([0081](../../../docs/beslut/0081-evaluate-statistik.md)).
- **Slutkoder** 0/1/3 ([0082](../../../docs/beslut/0082-evaluate-slutkod.md)). Exempelrapporter i `reports/` ([0083](../../../docs/beslut/0083-reports-i-repot.md)).

Kommandon: [docs/drift/kommandon.md](../../../docs/drift/kommandon.md). Frågefilen: [tests/fixtures/AGENTS.md](../../../tests/fixtures/AGENTS.md).
