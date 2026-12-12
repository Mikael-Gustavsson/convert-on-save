# Beroenden (crates)

Syfte: vilka crates som får användas och varför. **Inga nya crates utan motivering** i commit-meddelandet; en ny licens måste också godkännas i `about.toml` ([0089](../../../docs/beslut/0089-licenstexter-cargo-about.md)).

Riktlinjer: `tokio`, `reqwest` (bara `rustls`), `clap`, `serde`/`serde_json`, `toml`, `sha2`, `quick-xml`, `image`, `unicode-normalization`, `getrandom`/`rand`, `tracing`, `resvg`. Inte `serde_yaml` (arkiverat), inga OpenSSL-beroenden.

| Crate | Varför | Beslut |
|---|---|---|
| `unicode-normalization`, `getrandom` 0.4, `sha2` 0.11, `serde_json` | NFC, CSPRNG, SHA-256, JSONL; ingen `url`/`percent-encoding` | [0020](../../../docs/beslut/0020-wp3-crates.md) |
| `tokio`, `globset`, `yaml-rust2` (dev) | körtid, `exclude`-mönster, tolka frontmatter i tester; ingen `async-trait` | [0028](../../../docs/beslut/0028-wp4-crates-och-boxfuture.md) |
| `reqwest` 0.13, `rustls` 0.23 (`ring`), `tiff` 0.11, `png` 0.18, `wiremock` (dev) | HTTP utan OpenSSL/aws-lc-rs, TIFF-uppdelning; ingen `base64` | [0041](../../../docs/beslut/0041-wp5-crates-http-tls.md) |
| `image` 0.25, `quick-xml` 0.42 | avkodning/skalning, SVG-validering; ingen regex/base64 | [0063](../../../docs/beslut/0063-wp7-crates-image-quick-xml.md) |
| `resvg` 0.51 | SVG → PNG i rapporten | [0074](../../../docs/beslut/0074-resvg.md) |
| `bytes`, tokio-featuren `signal` | delade begäranskroppar, SIGTERM | [0105](../../../docs/beslut/0105-review-14-storleksgranser.md), [0100](../../../docs/beslut/0100-review-09-sigterm.md) |
| `webpki-roots`, `rcgen`/`tokio-rustls` (dev) | inbyggda rotcertifikat, https-tester | [0109](../../../docs/beslut/0109-fjarrmotorer-och-tls.md) |
| `inotify` 0.11 | händelser i `watch` (inte `notify`) | [0113](../../../docs/beslut/0113-inotify-crate.md) |

`mock-openai` har inga egna externa crates utöver `tokio` och `serde_json` ([0060](../../../docs/beslut/0060-mock-openai.md)).
