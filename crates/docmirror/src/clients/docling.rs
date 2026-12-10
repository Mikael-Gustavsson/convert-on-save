//! Adapter mot Docling.
//!
//! Kapslar skillnaderna mellan `docling-rs-serve` (backend `rs`, native-routen
//! `POST /v1/convert`) och Python-`docling-serve` (backend `py`, `POST /v1/convert/file`)
//! så att resten av koden ser en och samma modell av DoclingDocument.
//!
//! Implementeras i WP5.
