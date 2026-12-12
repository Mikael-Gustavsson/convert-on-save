# 0042 TLS i FROM scratch: tom rotlista

- **Datum:** 2026-12-10
- **Status:** Ersatt av [0109](0109-fjarrmotorer-och-tls.md) (inbyggda Mozilla-rötter)
- **Källa:** Implementationsval i WP5; tidigare i `AGENTS.md`.

## Beslut

**TLS i `FROM scratch`:** avbilden saknar CA-certifikat. Då byggs klienten med en tom rotlista (rustls-platform-verifier vägrar annars att starta), så `https://` kräver att certifikat monteras och `SSL_CERT_FILE` sätts. `http://` påverkas inte.

## Motivering

Avbilden saknar CA-certifikat.

## Konsekvenser

Se beslutet ovan.
