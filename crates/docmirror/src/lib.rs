//! `docmirror` speglar ett skrivskyddat källträd till ett målträd med en Markdown-fil per
//! källfil, central `_assets/`-katalog och `_index.jsonl`.
//!
//! Biblioteket innehåller all logik; binären (`main.rs`) är bara ett tunt skal kring
//! [`cli::run`]. Se `crates/docmirror/AGENTS.md` och `docs/kontrakt/utdata.md`.

pub mod cli;
pub mod clients;
pub mod config;
pub mod converters;
pub mod crawler;
pub mod evaluate;
pub mod fsio;
pub mod images;
pub mod index;
pub mod invariants;
pub mod logging;
pub mod model;
pub mod paths;
pub mod pipeline;
pub mod router;
pub mod svg_validate;
pub mod text;
pub mod watch;
pub mod writer;
