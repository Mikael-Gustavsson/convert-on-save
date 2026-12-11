//! Klient mot `svg-worker` (Unlimited-SVG bakom vLLM:s OpenAI-kompatibla API, WP7).
//!
//! Anropet är detsamma som i Unlimited-SVG:s `infer_vllm.py` (`docs/steg0-modeller.md`
//! 1.5): `POST {svg.url}/chat/completions` med `model` = `svg.model`
//! (`--served-model-name`), ett användarmeddelande med först bilden
//! (`image_url`, `data:image/png;base64,…` från [`crate::images::preprocess`]) och sedan
//! texten `<image> SVG:`, `temperature`, `top_p` 1, `max_tokens`, samt `top_k` 0 och
//! `repetition_penalty` 1 på toppnivå (de skickas som `extra_body` i referensklienten).
//! **Avvikelse:** `stream: false`. Referensklienten strömmar bara för att visa
//! förloppet; svaret blir detsamma, och ett helt svar är enklare att ta emot.
//! Tidsgränsen per anrop är `svg.timeout_secs` (en SVG med 30 000 token tar minuter).
//!
//! Samtidigheten begränsas av `svg.max_concurrency` (standard 1, `svg-worker` körs med
//! `--max-num-seqs 1`). Omförsök vid anslutningsfel och 429/502/503/504 enligt `[http]`.

use std::time::Duration;

use serde_json::{Value, json};
use thiserror::Error;

use crate::clients::http::{BodyError, HttpError, HttpService, read_body_limited};
use crate::clients::openai::{self, ModelCheckError};
use crate::config::{Config, SvgConfig};

/// Utrymme för JSON-omslaget runt SVG:n i ett svar från `svg-worker` (8 MiB); gränsen
/// för hela svaret är detta plus `svg.max_svg_bytes`.
pub const RESPONSE_OVERHEAD_BYTES: u64 = 8 * 1024 * 1024;

/// Prompten som Unlimited-SVG tränats med.
pub const PROMPT: &str = "<image> SVG:";

/// Fel i anropet (inte i modellens svar, som valideras av `svg_validate`).
#[derive(Debug, Error)]
pub enum SvgClientError {
    /// Tjänsten nåddes inte eller svarade inte i tid.
    #[error(transparent)]
    Http(#[from] HttpError),
    /// HTTP-status utanför 2xx.
    #[error("svg-worker answered HTTP {status}: {message}")]
    Status {
        /// Status.
        status: u16,
        /// Felmeddelandet (förkortat).
        message: String,
    },
    /// Svaret var inte ett chat.completion-svar.
    #[error("svg-worker returned an invalid response: {0}")]
    Invalid(String),
    /// Svaret är större än gränsen (8 MiB + `svg.max_svg_bytes`); räknas som ogiltigt
    /// modellsvar, inte som transportfel (granskningsfix 14).
    #[error("svg-worker response is larger than {limit} bytes")]
    TooLarge {
        /// Gränsen i byte.
        limit: u64,
    },
}

/// Klienten.
#[derive(Debug, Clone)]
pub struct SvgClient {
    http: HttpService,
    url: String,
    model: String,
    max_response_bytes: u64,
}

/// Anropets kropp (exponerad för tester).
pub fn request_body(model: &str, data_url: &str, temperature: f64, max_tokens: u32) -> Value {
    json!({
        "model": model,
        "messages": [{
            "role": "user",
            "content": [
                {"type": "image_url", "image_url": {"url": data_url}},
                {"type": "text", "text": PROMPT},
            ],
        }],
        "temperature": temperature,
        "top_p": 1,
        "max_tokens": max_tokens,
        "stream": false,
        "top_k": 0,
        "repetition_penalty": 1,
    })
}

impl SvgClient {
    /// Ur `[svg]` och `[http]`.
    pub fn from_config(config: &Config) -> Result<Self, HttpError> {
        let http = HttpService::new(
            "svg-worker",
            &config.http,
            Duration::from_secs(config.svg.timeout_secs),
            config.svg.max_concurrency,
        )?
        .with_bearer(config.svg.api_key.clone());
        Ok(Self::new(http, &config.svg.url, &config.svg.model)
            .with_max_response_bytes(RESPONSE_OVERHEAD_BYTES + config.svg.max_svg_bytes))
    }

    /// Med given HTTP-tjänst.
    pub fn new(http: HttpService, url: &str, model: &str) -> Self {
        Self {
            http,
            url: url.trim_end_matches('/').to_owned(),
            model: model.to_owned(),
            max_response_bytes: RESPONSE_OVERHEAD_BYTES + SvgConfig::default().max_svg_bytes,
        }
    }

    /// Största tillåtna svar i byte.
    pub fn with_max_response_bytes(mut self, limit: u64) -> Self {
        self.max_response_bytes = limit;
        self
    }

    /// Bas-URL.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Kontrollerar att `svg-worker` serverar `svg.model` (`GET /models`).
    pub async fn check_model(&self) -> Result<(), ModelCheckError> {
        openai::check_served_model(
            &self.http,
            &self.url,
            &self.model,
            " (svg.model must match --served-model-name of svg-worker)",
        )
        .await
    }

    /// Ett anrop: returnerar assistentens text (rå, före extraktion).
    pub async fn complete(
        &self,
        data_url: &str,
        temperature: f64,
        max_tokens: u32,
    ) -> Result<String, SvgClientError> {
        let url = format!("{}/chat/completions", self.url);
        // Kroppen delas mellan omförsöken (ingen kopia per försök).
        let body = bytes::Bytes::from(
            request_body(&self.model, data_url, temperature, max_tokens)
                .to_string()
                .into_bytes(),
        );
        let resp = self
            .http
            .send(&url, |c| {
                c.post(&url)
                    .header("content-type", "application/json")
                    .body(body.clone())
            })
            .await?;
        let status = resp.status();
        let bytes = match read_body_limited(self.http.name(), resp, self.max_response_bytes).await {
            Ok(b) => b,
            Err(BodyError::Http(e)) => return Err(e.into()),
            Err(BodyError::TooLarge { limit }) => return Err(SvgClientError::TooLarge { limit }),
        };
        if !status.is_success() {
            let text = String::from_utf8_lossy(&bytes);
            return Err(SvgClientError::Status {
                status: status.as_u16(),
                message: text.chars().take(300).collect(),
            });
        }
        let v: Value =
            serde_json::from_slice(&bytes).map_err(|e| SvgClientError::Invalid(e.to_string()))?;
        let choice = &v["choices"][0];
        let content = choice["message"]["content"]
            .as_str()
            .ok_or_else(|| SvgClientError::Invalid("no choices[0].message.content".into()))?;
        if choice["finish_reason"].as_str() == Some("length") {
            tracing::debug!(max_tokens, "svg-worker stopped at max_tokens");
        }
        Ok(content.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr09_request_shape_matches_reference_client() {
        let v = request_body("Unlimited-SVG", "data:image/png;base64,AAAA", 0.0, 30000);
        assert_eq!(v["model"], "Unlimited-SVG");
        let content = &v["messages"][0]["content"];
        assert_eq!(v["messages"][0]["role"], "user");
        assert_eq!(content[0]["type"], "image_url");
        assert_eq!(content[0]["image_url"]["url"], "data:image/png;base64,AAAA");
        assert_eq!(content[1], json!({"type": "text", "text": "<image> SVG:"}));
        assert_eq!(v["temperature"], 0.0);
        assert_eq!(v["top_p"], 1);
        assert_eq!(v["max_tokens"], 30000);
        assert_eq!(v["top_k"], 0);
        assert_eq!(v["repetition_penalty"], 1);
        assert_eq!(v["stream"], false);
    }
}
