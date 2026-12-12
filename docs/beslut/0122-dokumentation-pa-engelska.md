# 0122 Documentation in English

- **Date:** 2026-12-12
- **Status:** Active
- **Source:** The owner asked for the README and the release information to be converted to English so that international users can use the project, and then limited the work in `docs/` to documents relevant to a user (2026-12-12).

## Background

The repository has been public since 0.1.1 ([0121](0121-leverans-ghcr-och-fristaende-compose.md)). All documentation was in Swedish, following the rule in `AGENTS.md` ("documentation and comments in Swedish"), which shut out readers who do not read Swedish.

## Decision

- **User-facing documentation is in English:** `README.md`, `CHANGELOG.md`, `deploy/README.md` (published as `QUICKSTART.md`), `deploy/env.example`, the comments in `deploy/compose.yaml`, GitHub release notes, and in `docs/`: `arkitektur.md`, `kontrakt/`, `drift/`, `utveckling/`, `oppna-fragor.md`, `resultat.md` and the SVG diagrams. New user-facing documents are written in English.
- **File names and paths stay as they are** (`docs/drift/bevakning.md`, `docs/beslut/0001-…`), so that links from code, `AGENTS.md` files and old commits keep working.
- **Release information:** `CHANGELOG.md` uses the English Keep a Changelog sections (`Added`, `Changed`, `Fixed`, `Known limitations`, `Unreleased`). The release agent writes the release notes in English, and the release workflow adds the section `## Images`. The notes of the already published releases 0.1.0 and 0.1.1 are translated.
- **Stays in Swedish:** the decisions (`docs/beslut/`), `PRD.md`, `handoff.md`, the step-0 surveys (`steg0-*.md`), the investigations (`utredning-*.md`) and `omstrukturering-agents.md` (internal working material), `specifikation.md` and the landscape analysis (the original Swedish assignment), the `AGENTS.md` files and `docs/` files inside crates (agent instructions), comments in code, the Swedish test corpus and the labels docmirror writes in `DST` (part of the output contract; changing them requires a bumped `schema`).

## Consequences

- The rule in `AGENTS.md` and `docs/utveckling/kodkonventioner.md` now reads: code, identifiers and user-facing documentation in English; agent instructions, decisions, internal working documents and code comments may remain in Swedish.
- Translated headings change anchors; links to them were updated in the same work.
- Swedish literals in the documents (test data, OCR output, output labels) are kept and glossed where needed.
