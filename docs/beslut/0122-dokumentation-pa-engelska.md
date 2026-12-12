# 0122 Documentation in English

- **Date:** 2026-12-12
- **Status:** Active
- **Source:** The owner asked for the README, the release information and every document in `docs/` to be converted to English so that international users can use the project (2026-12-12).

## Background

The repository has been public since 0.1.1 ([0121](0121-leverans-ghcr-och-fristaende-compose.md)). All documentation was in Swedish, following the rule in `AGENTS.md` ("documentation and comments in Swedish"), which shut out readers who do not read Swedish.

## Decision

- **User-facing documentation is in English:** `README.md`, `CHANGELOG.md`, `deploy/README.md` (published as `QUICKSTART.md`), GitHub release notes, and every file in `docs/` including the decisions and the SVG diagrams. New documents in these places are written in English.
- **File names and paths stay as they are** (`docs/drift/bevakning.md`, `docs/beslut/0001-…`), so that links from code, `AGENTS.md` files and old commits keep working.
- **Release information:** `CHANGELOG.md` uses the English Keep a Changelog sections (`Added`, `Changed`, `Fixed`, `Known limitations`, `Unreleased`). The release agent writes the release notes in English, and the release workflow adds the section `## Images`. The notes of the already published releases 0.1.0 and 0.1.1 are translated.
- **Not changed by this decision:** `specifikation.md` and the landscape analysis (the original Swedish assignment), the `AGENTS.md` files and `docs/` files inside crates (agent instructions), comments in code, the Swedish test corpus and the labels docmirror writes in `DST` (part of the output contract; changing them requires a bumped `schema`).

## Consequences

- The rule in `AGENTS.md` now reads: code, identifiers and user-facing documentation in English; agent instructions and code comments may remain in Swedish.
- Translated headings change anchors; links to them were updated in the same work.
- Swedish literals in the documents (test data, OCR output, output labels) are kept and glossed where needed.
