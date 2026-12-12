# 0092 Skrivfel för en .md är ett fel för den filen

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Granskningsfixar (2026-12-11); regressionstester `review_01_*`; tidigare i `AGENTS.md`.

## Beslut

**Skrivfel för en `.md`** (ENAMETOOLONG, ENOTDIR, en katalog i vägen) är ett fel för just den filen. `.md` skrivs nu i huvudloopen (`pipeline::commit`) i ordningen assets → `.md` → `doc`-post. Misslyckas skrivningen skrivs ingen post. En befintlig post får `needs_retry`, filen listas som `failed` (slutkod 2) och försöks igen nästa körning. `reconcile` räknar en `.md` som är en katalog som saknad.

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
