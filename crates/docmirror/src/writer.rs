//! Skrivning till målträdet (`/dst`): atomisk skrivning via temporärfil
//! (`.docmirror-tmp-`) och rename, YAML-frontmatter, källrad, lägesmarkörer,
//! bildtextblock och relativa länkar till `_assets/`.
//!
//! Hålls separat från valet av målplats (se beslutet om behörigheter i AGENTS.md).
//!
//! Implementeras i WP4–WP5.
