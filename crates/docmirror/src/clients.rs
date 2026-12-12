//! HTTP-klienter mot övriga tjänster.
//!
//! `docmirror` pratar bara HTTP med `docling`, `granite-vlm` (via Docling; direkt bara
//! för modellkontrollen i [`openai`] och väckning och sömn i [`gate`]) och `svg-worker`.
//! Alla anrop har tidsgräns, omförsök med backoff och samtidighetsgräns per tjänst ([`http`]).

pub mod docling;
pub mod gate;
pub mod http;
pub mod openai;
pub mod svg;
