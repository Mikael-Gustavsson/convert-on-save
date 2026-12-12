# Stegen i `docmirror.Dockerfile`

Syfte: vilket `--target` som gör vad. Byggkontext är repots rot (`.dockerignore` där).

| Steg | Innehåll |
|---|---|
| `toolchain` | Rust + rustfmt + clippy + cargo-chef (bas för dev-tjänsterna i compose) |
| `planner` | `cargo chef prepare` → `recipe.json` |
| `deps` | `cargo chef cook`: beroenden cachas separat från egen kod |
| `builder` | statisk release-binär för `x86_64-unknown-linux-musl`, `THIRD-PARTY-CRATES.txt` |
| `lint` | `cargo fmt --check` + `cargo clippy -D warnings` |
| `test` | `cargo test` |
| `about-tool`, `licenses` | `cargo-about` och `THIRD-PARTY-LICENSES.txt` ([docker/docs/licenser.md](licenser.md)) |
| `mock-builder`, `mock-openai` | mocken som statisk binär `FROM scratch` |
| `runtime` (standard) | `FROM scratch`: `/docmirror`, `/config/config.toml`, `/licenses/`, tom `/state` ägd av 65532 |

- `target/` och cargo-registret ligger i cache-monteringar; binären kopieras ut i samma `RUN` som bygger den.
- Runtime-avbilden kontrolleras av release-kontrollen: inget skal, inga `bin/`, `lib/`, `usr/` ([0085](../../docs/beslut/0085-runtime-utan-skal.md)).
- Dev-profilen kompilerar `image`, `zune-jpeg`, `png` och deflate-cratarna med `opt-level = 3` ([0063](../../docs/beslut/0063-wp7-crates-image-quick-xml.md)).
- `.dockerignore` släpper igenom `tests/fixtures/**/*.md` ([0040](../../docs/beslut/0040-dockerignore-fixtures-md.md)).

Kommandon: [docs/utveckling/bygg-och-test.md](../../docs/utveckling/bygg-och-test.md).
