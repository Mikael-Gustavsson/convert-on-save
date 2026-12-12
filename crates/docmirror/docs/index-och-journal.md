# Index, journal, avstämning och sökvägar

Syfte: modulerna `index`, `fsio` och `paths`: hur `_index.jsonl` och journalen hålls konsistenta och hur målsökvägar bildas.

## Index och journal

- `_index.jsonl` har bara metadata ([0003](../../../docs/beslut/0003-index-bara-metadata.md)), ordning `meta`, `doc`, `asset` och sedan `key` ([0022](../../../docs/beslut/0022-index-sorteringsordning.md)).
- Ändringar går till en append-only-journal i `state_dir` med `fsync` per batch; återuppspelningen är idempotent ([0026](../../../docs/beslut/0026-journal.md)).
- Journalen hör till ett `DST` via `_meta.dst_id`; en främmande journal avvisas eller kastas med `--discard-journal` ([0095](../../../docs/beslut/0095-review-04-journal-per-dst.md)).
- Atomisk skrivning och städning av temporärfiler i `fsio` ([0021](../../../docs/beslut/0021-fsio-modul.md)).

## Avstämning

- `plan` läser, `apply` städar temporärfiler, asset-filer utan post och tomma shard-kataloger; resten avgör pipelinen ([0027](../../../docs/beslut/0027-avstamning-plan-apply.md)).
- `reconcile` räknar en `.md` som är en katalog som saknad ([0092](../../../docs/beslut/0092-review-01-skrivfel-md.md)).

## Sökvägar och id:n

- Id:n: 128 bitar, Crockford base32, utfyllnad sist ([0023](../../../docs/beslut/0023-id-kodning.md)).
- Kollisioner efter NFC/skiftläge får suffix `~<6 tecken>` ([0024](../../../docs/beslut/0024-kollisioner-i-malsokvagar.md)); `\` och styrtecken ersätts i målsökvägen (`paths::target_base`) ([0093](../../../docs/beslut/0093-review-02-backslash-och-styrtecken.md)).
- Länkkodning och `source_url` ([0025](../../../docs/beslut/0025-lankkodning.md)); `paths::fold_key` för jämförelse i annan form ([0097](../../../docs/beslut/0097-review-06-borttagning-skiftlage.md)).
- `exclude` och markörfilen jämförs i NFC ([0098](../../../docs/beslut/0098-review-07-exclude-nfc.md)).
