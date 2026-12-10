//! Gemensamt för OpenAI-kompatibla tjänster (vLLM i `granite-vlm` och `svg-worker`):
//! modellistan `GET {base}/models` och kontrollen att rätt modell serveras (WP6).
//!
//! `docmirror` anropar inte `granite-vlm` för konvertering (det gör Docling), men vid
//! start kontrolleras att tjänsten serverar den modell som `--model`/`vlm.model` anger.
//! Annars skulle Docling skicka anrop som vLLM avvisar med 404 ("model does not
//! exist") och varje skannad PDF bli `partial`.

use std::time::Duration;

use serde::Deserialize;
use thiserror::Error;

use crate::clients::http::{HttpError, HttpService, error_chain};

/// Fel vid kontrollen av modellistan.
#[derive(Debug, Error)]
pub enum ModelCheckError {
    /// Tjänsten kunde inte nås.
    #[error(transparent)]
    Http(#[from] HttpError),
    /// Tjänsten svarade, men inte med en modellista.
    #[error("{service} at {url} answered HTTP {status} to GET /models")]
    Status {
        /// Tjänstens namn.
        service: String,
        /// Anropad URL.
        url: String,
        /// HTTP-status.
        status: u16,
    },
    /// Svaret gick inte att tolka.
    #[error("{service} at {url} returned an invalid model list: {message}")]
    Invalid {
        /// Tjänstens namn.
        service: String,
        /// Anropad URL.
        url: String,
        /// Orsak.
        message: String,
    },
    /// Fel modell serveras.
    #[error("{service} at {base} serves {served:?}, but docmirror expects {expected:?}{hint}")]
    WrongModel {
        /// Tjänstens namn.
        service: String,
        /// Bas-URL.
        base: String,
        /// Modellerna som serveras.
        served: Vec<String>,
        /// Förväntad modell.
        expected: String,
        /// Tips om hur det rättas.
        hint: String,
    },
}

#[derive(Debug, Deserialize)]
struct ModelList {
    data: Vec<ModelEntry>,
}

#[derive(Debug, Deserialize)]
struct ModelEntry {
    id: String,
}

/// `GET {base}/models`: id:n för de modeller som serveras (vLLM: `--served-model-name`).
pub async fn served_models(http: &HttpService, base: &str) -> Result<Vec<String>, ModelCheckError> {
    let url = format!("{}/models", base.trim_end_matches('/'));
    let resp = http
        .send(&url, |c| c.get(&url).timeout(Duration::from_secs(10)))
        .await?;
    let status = resp.status();
    if !status.is_success() {
        return Err(ModelCheckError::Status {
            service: http.name().to_owned(),
            url,
            status: status.as_u16(),
        });
    }
    let body = resp.bytes().await.map_err(|e| HttpError::Request {
        service: http.name().to_owned(),
        message: error_chain(&e),
    })?;
    let list: ModelList = serde_json::from_slice(&body).map_err(|e| ModelCheckError::Invalid {
        service: http.name().to_owned(),
        url: url.clone(),
        message: e.to_string(),
    })?;
    Ok(list.data.into_iter().map(|m| m.id).collect())
}

/// Kontrollerar att `expected` finns bland modellerna som tjänsten på `base` serverar.
/// `hint` läggs till i felmeddelandet.
pub async fn check_served_model(
    http: &HttpService,
    base: &str,
    expected: &str,
    hint: &str,
) -> Result<(), ModelCheckError> {
    let served = served_models(http, base).await?;
    if served.iter().any(|m| m == expected) {
        Ok(())
    } else {
        Err(ModelCheckError::WrongModel {
            service: http.name().to_owned(),
            base: base.to_owned(),
            served,
            expected: expected.to_owned(),
            hint: hint.to_owned(),
        })
    }
}
