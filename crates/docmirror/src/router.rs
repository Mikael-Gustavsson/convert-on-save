//! Routing av källfiler till konverteringsväg.
//!
//! Avgör per fil om den går den native vägen (Office, HTML, Markdown, CSV, PDF med
//! textlager), VLM-vägen (skannade PDF:er, bilder med text) eller blir `unsupported`.
//!
//! Implementeras i WP4 (tabell) och WP6 (VLM).
