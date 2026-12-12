# 0001 docmirror pratar bara HTTP och är FROM scratch

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** `AGENTS.md` avsnitt 2, Arkitektur; tidigare i `AGENTS.md`.

## Beslut

**Varför `docmirror` bara pratar HTTP och är `FROM scratch`:** all ML (Docling, ONNX, vLLM) ligger i egna containrar bakom HTTP. `docmirror` länkar därför inte in någon ML-runtime eller C-bibliotek och kan byggas som en statisk binär utan skal, pakethanterare eller libc i avbilden. Det ger en liten avbild med minimal attackyta, utbytbara backends (`docling.backend = "rs" | "py"`) och mockbara gränssnitt i testerna. Konsekvens: hälsokontrollen är ett eget underkommando, `docmirror healthcheck`, eftersom avbilden saknar curl.

## Motivering

Liten avbild utan skal och libc, utbytbara backends och mockbara gränssnitt i testerna.

## Konsekvenser

Ingen ML-runtime länkas in; hälsokontrollen är underkommandot `docmirror healthcheck`.
