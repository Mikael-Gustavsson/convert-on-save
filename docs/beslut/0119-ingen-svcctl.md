# 0119 Ingen svcctl: CPU-tjänsterna stoppas inte vid tomgång

- **Datum:** 2026-12-12
- **Status:** Gällande
- **Källa:** Beslut av användaren 2026-12-12; ändrar rekommendationen i `docs/utredning-bevakning.md` avsnitt 4.4, 5 och 8 (steg 11.4).

## Beslut

WP11 steg 11.4 (`svcctl` bakom en låst docker-socket-proxy, profilen `idle-stop`, gate-backend `svcctl`) genomförs inte. Modelltjänsterna på CPU stoppas inte vid tomgång. `granite-cpu` och `svg-cpu` släpper modellen med `MODEL_IDLE_UNLOAD_SECS`; `cpu-vlm-vllm` och `docling` ligger kvar med sitt vilominne. Ingen mätning av minnet efter avlastning görs.

## Motivering

Ett enklare system väger tyngre än det minne som kan frigöras. Utredningen rekommenderade `svcctl` innan WP10 gav CPU-servrarna egen avlastning vid tomgång, och vilobelastningen antas vara låg nog. `svcctl` skulle tillföra en ny crate, en tredjepartsavbild (socket-proxyn), ett nytt nätverk och en väg till Docker-socketen, med tillhörande säkerhetsyta.

## Konsekvenser

- WP11 återstår bara med 11.2 (ModelGate med vLLM:s sovläge i `gpu`, backend `none` och `vllm-sleep`) och 11.5 (dokumentation).
- Behöver `cpu-vlm-vllm` (cirka 6,7 GiB i vila) frigöra minne får driftansvarig stoppa tjänsten för hand, eller använda `granite-cpu` i stället.
- Visar det sig i drift att vilominnet är ett problem tas frågan upp igen med ett nytt beslut; underlaget finns i `docs/utredning-bevakning.md`.
