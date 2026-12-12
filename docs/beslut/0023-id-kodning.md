# 0023 Kodning av id:n

- **Datum:** 2026-12-10
- **Status:** Gällande
- **Källa:** Implementationsval i WP3; tidigare i `AGENTS.md`.

## Beslut

**Id-kodning:** 128 bitar kodas från mest signifikanta biten med två nollbitar utfyllnad **sist**, så att första tecknet (shard) är jämnt fördelat över 32 tecken. Genererade id:n slutar därför på `0 4 8 c g m r w`; tolkningen godtar alla alfabetstecken.

## Motivering

Jämnt fördelad shard (första tecknet).

## Konsekvenser

Se beslutet ovan.
