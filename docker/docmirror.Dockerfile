# syntax=docker/dockerfile:1
#
# Flerstegsbygge för docmirror. Varje steg kan väljas med --target:
#
#   toolchain  Rust + rustfmt + clippy + cargo-chef (bas för dev-tjänsterna i compose)
#   planner    cargo chef prepare -> recipe.json
#   deps       cargo chef cook (beroenden cachas separat från egen kod)
#   builder    statisk release-binär för x86_64-unknown-linux-musl
#   lint       cargo fmt --check + cargo clippy -D warnings
#   test       cargo test
#   about-tool cargo-about (låst version) för licenstexterna
#   licenses   THIRD-PARTY-LICENSES.txt med fullständiga licenstexter (about.toml, about.hbs)
#   mock-openai  FROM scratch: OpenAI-kompatibel mock (granite-vlm/svg-worker) för profilen mock
#   runtime    FROM scratch: bara binären, exempelkonfiguration och licenser (standard)
#
# Exempel:
#   docker build -f docker/docmirror.Dockerfile --target lint .
#   docker build -f docker/docmirror.Dockerfile --target test .
#   docker build -f docker/docmirror.Dockerfile -t docmirror:dev .
#
# target/ och cargo-registret ligger i cache-monteringar (RUN --mount=type=cache).
# Därför kopieras binären ut ur target/ i samma RUN som bygger den.

ARG RUST_IMAGE=rust:1.100.1-alpine3.24@sha256:18f976945a72e7862f00f6aa3b3c96e4abb0db4316dbb098498b0eb1b936c915
ARG CARGO_CHEF_VERSION=0.1.78
ARG CARGO_ABOUT_VERSION=0.9.3
ARG TARGET_TRIPLE=x86_64-unknown-linux-musl

# ---------------------------------------------------------------------------
FROM ${RUST_IMAGE} AS toolchain
ARG CARGO_CHEF_VERSION
# musl-dev: C-runtime för statisk länkning. file: kontroll av att binären är statisk.
RUN apk add --no-cache musl-dev file \
 && rustup component add rustfmt clippy
RUN --mount=type=cache,id=docmirror-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    cargo install cargo-chef --version "${CARGO_CHEF_VERSION}" --locked
WORKDIR /work

# ---------------------------------------------------------------------------
FROM toolchain AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

# ---------------------------------------------------------------------------
# Beroenden byggs för alla tre användningar: release (builder), clippy (lint) och
# test-profilen (test). Steget körs om bara när recipe.json ändras.
FROM toolchain AS deps
ARG TARGET_TRIPLE
COPY --from=planner /work/recipe.json recipe.json
RUN --mount=type=cache,id=docmirror-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=docmirror-cargo-target,target=/work/target,sharing=locked \
    cargo chef cook --release --locked --target "${TARGET_TRIPLE}" --recipe-path recipe.json \
 && cargo chef cook --clippy --all-targets --locked --recipe-path recipe.json \
 && cargo chef cook --tests --locked --recipe-path recipe.json

# ---------------------------------------------------------------------------
FROM deps AS builder
ARG TARGET_TRIPLE
COPY . .
# touch: källfilerna kan ha äldre mtime än cachade artefakter från cook-steget, och
# då skulle cargo felaktigt anse egen kod som oförändrad.
RUN --mount=type=cache,id=docmirror-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=docmirror-cargo-target,target=/work/target,sharing=locked \
    find crates -name '*.rs' -exec touch {} + \
 && cargo build --release --locked --target "${TARGET_TRIPLE}" --bin docmirror \
 && mkdir -p /out/state /out/licenses \
 && cp "target/${TARGET_TRIPLE}/release/docmirror" /out/docmirror \
 && file /out/docmirror \
 && file /out/docmirror | grep -Eq 'static(-pie)? linked' \
 && cargo tree --locked --edges normal --prefix none --format '{p} {l}' --target "${TARGET_TRIPLE}" \
      | sort -u > /out/licenses/THIRD-PARTY-CRATES.txt

# ---------------------------------------------------------------------------
FROM deps AS lint
COPY . .
RUN --mount=type=cache,id=docmirror-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=docmirror-cargo-target,target=/work/target,sharing=locked \
    find crates -name '*.rs' -exec touch {} + \
 && cargo fmt --all --check \
 && cargo clippy --all-targets --locked -- -D warnings

# ---------------------------------------------------------------------------
FROM deps AS test
COPY . .
RUN --mount=type=cache,id=docmirror-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=docmirror-cargo-target,target=/work/target,sharing=locked \
    find crates -name '*.rs' -exec touch {} + \
 && cargo test --locked

# ---------------------------------------------------------------------------
# Fullständiga licenstexter för de crates som länkas in i den statiska binären (WP9).
# cargo-about installeras i ett eget steg (cachas oberoende av egen kod); `--fail`
# avbryter bygget om en licens saknas i about.toml:s `accepted` eller inte kan fastställas.
FROM toolchain AS about-tool
ARG CARGO_ABOUT_VERSION
RUN --mount=type=cache,id=docmirror-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    cargo install cargo-about --version "${CARGO_ABOUT_VERSION}" --locked --features cli

FROM about-tool AS licenses
COPY . .
RUN --mount=type=cache,id=docmirror-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    mkdir -p /out \
 && cargo about generate --locked --fail --manifest-path crates/docmirror/Cargo.toml \
      --output-file /out/THIRD-PARTY-LICENSES.txt about.hbs \
 && grep -q 'Apache License' /out/THIRD-PARTY-LICENSES.txt \
 && grep -q 'Permission is hereby granted' /out/THIRD-PARTY-LICENSES.txt

# ---------------------------------------------------------------------------
# Mock av granite-vlm/svg-worker (profilen mock, testerna): statisk binär i en tom
# avbild. Står före runtime så att runtime förblir standardsteget.
FROM deps AS mock-builder
ARG TARGET_TRIPLE
COPY . .
RUN --mount=type=cache,id=docmirror-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=docmirror-cargo-target,target=/work/target,sharing=locked \
    find crates -name '*.rs' -exec touch {} + \
 && cargo build --release --locked --target "${TARGET_TRIPLE}" -p mock-openai --bin mock-openai \
 && mkdir -p /out \
 && cp "target/${TARGET_TRIPLE}/release/mock-openai" /out/mock-openai \
 && file /out/mock-openai | grep -Eq 'static(-pie)? linked'

FROM scratch AS mock-openai
COPY --from=mock-builder /out/mock-openai /mock-openai
COPY LICENSE /licenses/LICENSE
USER 65532:65532
EXPOSE 8000
ENTRYPOINT ["/mock-openai"]

# ---------------------------------------------------------------------------
# Standardsteget: statisk binär i en tom avbild, numerisk icke-root-användare.
FROM scratch AS runtime
COPY --from=builder /out/docmirror /docmirror
COPY config.toml /config/config.toml
COPY LICENSE /licenses/LICENSE
COPY --from=builder /out/licenses/THIRD-PARTY-CRATES.txt /licenses/THIRD-PARTY-CRATES.txt
COPY --from=licenses /out/THIRD-PARTY-LICENSES.txt /licenses/THIRD-PARTY-LICENSES.txt
# Tom /state ägd av 65532: en ny namngiven volym ärver ägaren och blir skrivbar.
COPY --from=builder --chown=65532:65532 /out/state /state
USER 65532:65532
ENTRYPOINT ["/docmirror"]
CMD ["--help"]
