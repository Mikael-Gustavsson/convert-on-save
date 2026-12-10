//! HTTP-klienter mot övriga tjänster.
//!
//! `docmirror` pratar bara HTTP med `docling`, `granite-vlm` (via Docling; direkt bara
//! för modellkontrollen i [`openai`]) och `svg-worker`. Alla anrop har tidsgräns,
//! omförsök med backoff och samtidighetsgräns per tjänst ([`http`]).

pub mod docling;
pub mod http;
pub mod openai;
pub mod svg;
