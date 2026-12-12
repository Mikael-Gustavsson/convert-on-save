# Licenser i avbilderna

Syfte: hur licenstexterna för Rust-beroendena tas fram och vad som bryter bygget.

- Runtime-avbilden har `/licenses/LICENSE`, `/licenses/THIRD-PARTY-CRATES.txt` (från `cargo tree`) och `/licenses/THIRD-PARTY-LICENSES.txt` (fullständiga texter, cirka 215 kB) ([0019](../../docs/beslut/0019-licenser-i-runtime-avbilden.md)).
- Steget `about-tool` installerar `cargo-about` 0.9.3; steget `licenses` kör `cargo about generate --locked --fail` med `about.toml` och `about.hbs` i repots rot ([0089](../../docs/beslut/0089-licenstexter-cargo-about.md)).
- Bara licenser i `accepted` i `about.toml` godtas. En ny licens (t.ex. `webpki-roots` med CDLA-Permissive-2.0, [0109](../../docs/beslut/0109-fjarrmotorer-och-tls.md)) läggs till där med motivering; `notify` valdes bort för att CC0-1.0 inte finns i listan ([0113](../../docs/beslut/0113-inotify-crate.md)).
