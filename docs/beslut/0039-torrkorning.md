# 0039 Torrkörning (--dry-run)

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP4; tidigare i `AGENTS.md`.

## Beslut

**Torrkörning** läser index och journal utan att öppna journalen för skrivning; varken `DST` eller `state_dir` skapas eller ändras, och körloggen skrivs inte.

## Motivering

En torrkörning får inte ändra något.

## Konsekvenser

Se beslutet ovan.
