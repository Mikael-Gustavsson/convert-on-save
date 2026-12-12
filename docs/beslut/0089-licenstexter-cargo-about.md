# 0089 Fullständiga licenstexter med cargo-about

- **Datum:** 2026-12-10/11
- **Status:** Gällande
- **Källa:** Implementationsval i WP9; tidigare i `AGENTS.md`.

## Beslut

**Licenstexter:** steget `about-tool` installerar `cargo-about` 0.9.3 (`--locked --features cli`; utan `cli` byggs ingen binär), steget `licenses` kör `cargo about generate --locked --fail` för `crates/docmirror` med `about.toml` och `about.hbs` i roten (inte i `docker/`, som är undantagen i `.dockerignore`). Bara mål `x86_64-unknown-linux-musl`, utan dev- och byggberoenden, egna crates (`publish = false`) utelämnas. Tillåtna licenser: MIT, Apache-2.0, Unicode-3.0, BSD-3-Clause, BSD-2-Clause, ISC, Zlib, 0BSD, Unlicense, Apache-2.0 WITH LLVM-exception, BSL-1.0; `workarounds = ["ring", "rustls"]`. Nyckeln `no-clearly-defined` finns inte i 0.9 (konfigurationen avvisas). Resultatet `/licenses/THIRD-PARTY-LICENSES.txt` (cirka 215 kB) ligger bredvid `THIRD-PARTY-CRATES.txt`. En ny licens bryter bygget med flit.

## Motivering

Se beslutet ovan.

## Konsekvenser

En ny licens bryter bygget med flit. Se [docker/docs/licenser.md](../../docker/docs/licenser.md).
