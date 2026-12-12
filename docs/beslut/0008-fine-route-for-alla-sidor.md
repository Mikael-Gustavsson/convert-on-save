# 0008 Täthetsroutern (500M): fine_route för alla sidor

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Steg 0 (`docs/steg0-*.md`); tidigare i `AGENTS.md`.

## Beslut

**Täthetsroutern (500M):** routern kan inte köras på klientsidan (`docmirror` är `FROM scratch` utan ML, och varken docling-rs-serve eller docling-serve kör den mot extern vLLM). Därför skickas `fine_route=true` för **alla** sidor som standard, via `DOCLING_RS_VLM_EXTRA_BODY='{"mm_processor_kwargs":{"fine_route":true}}'` i compose och `--trust-request-mm-kwargs` på `granite-vlm`. Konfigurerbart (`vlm.fine_route`, `GRANITE_FINE_ROUTE`; från WP6 sätts extra body av `docling`s startskript). 2B saknar fin väg och får ingen extra body.

## Motivering

Routern kan inte köras på klientsidan.

## Konsekvenser

2B får ingen extra body.
