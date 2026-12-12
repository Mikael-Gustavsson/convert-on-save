# 0095 Journalen hör till ett DST

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Granskningsfixar (2026-12-11); regressionstester `review_04_*`; tidigare i `AGENTS.md`.

## Beslut

**Journalen hör till ett `DST`.** `_meta.dst_id` skapas vid första öppningen och skrivs som journalhuvud. En främmande journal avvisas, eller kastas med `--discard-journal`. En journal utan huvud (äldre version) godtas. Använd en state-volym per `DST`.

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
