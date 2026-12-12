# AGENTS.md – crates/docmirror

Syfte: Rust-binären `docmirror` (crawl, routing, HTTP mot Docling och modelltjänsterna, bildflöde och SVG-validering, skrivning, index, journal, `watch`, `evaluate`). Byggs som statisk musl-binär i en avbild `FROM scratch`. Reglerna i [rotens AGENTS.md](../../AGENTS.md) gäller också.

## Regler för den här craten

- **Utdatakontraktet** ([docs/kontrakt/utdata.md](../../docs/kontrakt/utdata.md)) är publikt. Format för källrad, markörer, bildtextblock och index ändras bara med höjt `schema`.
- **Bara HTTP mot tjänsterna**, ingen ML-runtime och inga C-bibliotek ([0001](../../docs/beslut/0001-docmirror-bara-http-from-scratch.md)). Inga OpenSSL-beroenden.
- `unsafe_code = "forbid"`, `clippy::unwrap_used` m.fl. i workspace-lints. `anyhow` i binär- och kommandolagret, `thiserror` i biblioteksmoduler, `tracing` för loggning.
- Nya crates bara med motivering i commit-meddelandet; läs [crates/docmirror/docs/crates.md](docs/crates.md) först.
- Nya beteenden har tester med krav-ID (t.ex. `FR-12`) i namn eller kommentar. Docling och `svg-worker` mockas; se [crates/docmirror/docs/testning.md](docs/testning.md).
- Skrivningar till `DST` går via `fsio` (temporärfil, `fsync`, `rename`). Ordning per dokument: assets → `.md` → `doc`-post i journalen.
- Kod och identifierare på engelska, kommentarer på svenska, fel- och loggmeddelanden på engelska.

## Uppgift → läs detta

| Uppgift | Läs |
|---|---|
| Hitta rätt modul | [crates/docmirror/docs/moduler.md](docs/moduler.md) |
| Flödet från crawl till index | [crates/docmirror/docs/dataflode.md](docs/dataflode.md) |
| Mellanmodellen `ConvertedDocument` | [crates/docmirror/docs/mellanmodell.md](docs/mellanmodell.md) |
| `convert`: inkrementellt, `--force`, `--prune`, `needs_retry`, avbrott | [crates/docmirror/docs/pipeline.md](docs/pipeline.md) |
| Bilder, klassificering, SVG | [crates/docmirror/docs/bilder-och-svg.md](docs/bilder-och-svg.md) |
| Docling-klienten, mappning, VLM-vägen | [crates/docmirror/docs/docling-klient.md](docs/docling-klient.md) |
| Textnormalisering och avstavning | [crates/docmirror/docs/textnormalisering.md](docs/textnormalisering.md) |
| Index, journal, avstämning, sökvägar, id:n | [crates/docmirror/docs/index-och-journal.md](docs/index-och-journal.md) |
| `watch` | [crates/docmirror/docs/watch.md](docs/watch.md) |
| Väcka och söva modelltjänsterna (`ModelGate`) | [crates/docmirror/docs/modellgrind.md](docs/modellgrind.md) |
| `evaluate` | [crates/docmirror/docs/evaluate.md](docs/evaluate.md) |
| Tester och testnamn | [crates/docmirror/docs/testning.md](docs/testning.md) |
| Beroenden | [crates/docmirror/docs/crates.md](docs/crates.md) |
| Konfigurationsnycklar | [docs/drift/konfiguration.md](../../docs/drift/konfiguration.md) och `config.toml` |

## Kommandon

```sh
docker compose --profile dev run --rm fmt
docker compose --profile dev run --rm lint
docker compose --profile dev run --rm test
docker compose --profile dev run --rm itest   # mot riktig docling-rs-serve
```

Mer: [docs/utveckling/bygg-och-test.md](../../docs/utveckling/bygg-och-test.md).
