# AGENTS.md – docmirror

`docmirror` speglar ett skrivskyddat källträd (`SRC`) till ett målträd (`DST`) med en Markdown-fil per källfil, så att en LLM kan hitta och citera allt ett projekt har producerat med `rg`, `grep`, `find` och `cat`, utan vektordatabas och utan RAG. Text i bilder, tabeller och diagram blir sökbar, och varje träff kan härledas till originalfilen och helst till sida, bild eller blad. Diagram och ritningar vektoriseras till SVG med Unlimited-SVG; foton behålls som raster.

Underlag: `specifikation.md` (uppdraget; gäller vid konflikt), `docs/PRD.md` (krav och arbetspaket), `docs/steg0-*.md` (verifierade API-fakta och versionslåsningar). Läs bara det som tabellen nedan pekar ut för uppgiften.

## Regler som alltid gäller

- **Allt i containrar.** Anta eller installera aldrig en lokal Rust- eller Python-verktygskedja. Värden behöver bara Docker (BuildKit, compose v2) eller Podman.
- **Skriv aldrig till källträdet** (`/src` monteras `:ro`). Lägg inget i `DST` som [utdatakontraktet](docs/kontrakt/utdata.md) inte tillåter (loggar, manifest, temporärfiler, bilder utanför `_assets/`).
- **Utdataformatet är ett publikt gränssnitt.** Källrad, lägesmarkörer, bildtextblock och index ändras bara med höjt `schema`.
- Länka aldrig in ML-runtimes (Docling, ONNX Runtime, torch …) i `docmirror`; den pratar bara HTTP.
- Patcha paket bara i `svg-worker`-avbildens build (`docker/svg-worker.Dockerfile`), aldrig någon annanstans eller vid körning.
- Öppna aldrig utgående nätverk från `backend`-nätverket (`internal: true`).
- Checka aldrig in modellvikter, `.env` eller testdata med personuppgifter.
- Nya crates kräver motivering i commit-meddelandet. `Cargo.lock` checkas in, alla byggen körs med `--locked`, tredjepartsavbilder låses med tagg + digest.
- `fmt`, `lint` och `test` ska vara gröna före varje commit. Pre-commit-hooken kör dem i container (aktiveras med `git config --local core.hooksPath .githooks`); hoppa aldrig över den.
- **Kod, identifierare och användardokumentation på engelska** (`README.md`, `CHANGELOG.md`, `deploy/README.md`, release-anteckningar och användarnära dokument i `docs/`; [beslut 0122](docs/beslut/0122-dokumentation-pa-engelska.md)). Agentinstruktioner (`AGENTS.md`), beslut, interna arbetsdokument och kodkommentarer får vara på svenska. Fel- och loggmeddelanden på engelska.
- **Nya beslut** skrivs som en ny fil i [docs/beslut/](docs/beslut/README.md), aldrig i `AGENTS.md`. Avvikelser från `specifikation.md` kräver ett beslut. Nya öppna frågor förs in i [docs/oppna-fragor.md](docs/oppna-fragor.md).

## Uppgift → läs detta

| Uppgift | Läs |
|---|---|
| Ta över arbetet: läge, öppna ärenden, fallgropar | [docs/handoff.md](docs/handoff.md) |
| Ändra något som syns i `DST` (`.md`, markörer, index, assets) | [docs/kontrakt/utdata.md](docs/kontrakt/utdata.md), sedan [crates/docmirror/AGENTS.md](crates/docmirror/AGENTS.md) |
| Rust-koden i `docmirror` | [crates/docmirror/AGENTS.md](crates/docmirror/AGENTS.md) |
| Mocken av modelltjänsterna | [crates/mock-openai/AGENTS.md](crates/mock-openai/AGENTS.md) |
| Dockerfiler, avbilder, digests, licenser | [docker/AGENTS.md](docker/AGENTS.md) |
| CPU-modellservrarna (Python) | [docker/cpu-server/AGENTS.md](docker/cpu-server/AGENTS.md) |
| `compose.yaml`, profiler, tjänster, nätverk | [docs/drift/profiler.md](docs/drift/profiler.md) |
| Användarens stack: `deploy/compose.yaml`, `deploy/compose.gpu.yaml`, snabbstarten, publicering på ghcr.io | [deploy/README.md](deploy/README.md), [docs/drift/gpu.md](docs/drift/gpu.md), [docs/utveckling/release.md](docs/utveckling/release.md) |
| Drift med `watch` och `convert` | [docs/drift/bevakning.md](docs/drift/bevakning.md) |
| Köra `convert`, `evaluate`, `watch`, `check` | [docs/drift/kommandon.md](docs/drift/kommandon.md) |
| Konfiguration och miljövariabler | [docs/drift/konfiguration.md](docs/drift/konfiguration.md) |
| Bygga och testa | [docs/utveckling/bygg-och-test.md](docs/utveckling/bygg-och-test.md) |
| Integrationstester (mock, watch, GPU, CPU-modeller) | [docs/utveckling/integrationstester.md](docs/utveckling/integrationstester.md) |
| Kodkonventioner | [docs/utveckling/kodkonventioner.md](docs/utveckling/kodkonventioner.md) |
| Release | [docs/utveckling/release.md](docs/utveckling/release.md), [scripts/AGENTS.md](scripts/AGENTS.md) |
| Testkorpus och `questions.jsonl` | [tests/fixtures/AGENTS.md](tests/fixtures/AGENTS.md) |
| Varför något är som det är | [docs/beslut/README.md](docs/beslut/README.md) |
| Uppmätta resultat och tider | [docs/resultat.md](docs/resultat.md) |
| Öppna frågor | [docs/oppna-fragor.md](docs/oppna-fragor.md) |
| Översikt med diagram | [docs/arkitektur.md](docs/arkitektur.md) |
| Var en text ur gamla `AGENTS.md` hamnade | [docs/omstrukturering-agents.md](docs/omstrukturering-agents.md) |

## Kommandon (profilen `dev`)

```sh
docker compose --profile dev run --rm fmt      # cargo fmt --all (skriver i källträdet)
docker compose --profile dev run --rm lint     # cargo fmt --check + clippy -D warnings
docker compose --profile dev run --rm test     # cargo test --locked
```

Allt annat: [docs/utveckling/bygg-och-test.md](docs/utveckling/bygg-och-test.md).
