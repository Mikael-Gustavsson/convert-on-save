//! Gemensamt HTTP-lager för alla klienter (NFR-06): tidsgränser, omförsök med
//! exponentiell backoff och en samtidighetsgräns (semafor) per tjänst.
//!
//! **Omförsök** görs vid anslutningsfel (tjänsten nås inte) och vid HTTP 429, 502, 503
//! och 504, högst `http.max_retries` gånger. Väntetiden börjar på
//! `http.backoff_initial_ms`, fördubblas per försök och begränsas av
//! `http.backoff_max_ms`; en `Retry-After`-header i sekunder vinner om den är kortare än
//! taket. HTTP 500 försöks **inte** om: docling-rs svarar 500 när själva konverteringen
//! misslyckas (OpenAPI: "Conversion failed"), och samma fil ger samma fel igen.
//! Tidsgräns för hela anropet (läsfel efter att anslutningen etablerats) försöks inte
//! heller om, eftersom ett dokument som tar längre tid än gränsen gör det igen.
//!
//! **Samtidighet:** ett tillstånd ur semaforen hålls under ett försök, inte under
//! backoff, så att andra anrop kan använda tjänsten medan ett väntar.
//!
//! **TLS:** bara rustls med `ring` (ingen OpenSSL, ingen aws-lc), så att binären kan
//! byggas statiskt för musl. `FROM scratch`-avbilden saknar CA-certifikat, så Mozillas
//! rötter är inbyggda (`webpki-roots`); egen CA läggs till med `SSL_CERT_FILE` eller
//! `http.extra_ca_file` (WP10). Tjänsterna i compose nås normalt över det
//! interna `backend`-nätverket med `http://`; fjärrmotorer med `https://`.
//!
//! **API-nyckel:** en tjänst kan ha en nyckel ([`HttpService::with_bearer`]) som skickas
//! som `Authorization: Bearer` i varje anrop (reqwest märker huvudet som känsligt).
//! Nyckeln loggas aldrig.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use reqwest::{RequestBuilder, Response, StatusCode};
use thiserror::Error;
use tokio::sync::Semaphore;

use crate::config::{HttpConfig, Secret};

/// Fel från HTTP-lagret.
#[derive(Debug, Error)]
pub enum HttpError {
    /// Tjänsten gick inte att nå (anslutningsfel efter alla omförsök).
    #[error("{service} is unreachable at {url}: {message}")]
    Unreachable {
        /// Tjänstens namn.
        service: String,
        /// Anropad URL.
        url: String,
        /// Underliggande fel.
        message: String,
    },
    /// Tidsgränsen för anropet passerades.
    #[error("{service} did not answer within {secs} s ({url})")]
    Timeout {
        /// Tjänstens namn.
        service: String,
        /// Anropad URL.
        url: String,
        /// Tidsgränsen.
        secs: u64,
    },
    /// Övriga fel i anropet (t.ex. avbruten överföring).
    #[error("request to {service} failed: {message}")]
    Request {
        /// Tjänstens namn.
        service: String,
        /// Underliggande fel.
        message: String,
    },
    /// Klienten kunde inte byggas.
    #[error("cannot build HTTP client: {0}")]
    Build(String),
}

/// Inställningar för omförsök.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Antal omförsök efter första försöket.
    pub max_retries: u32,
    /// Första väntetiden.
    pub initial: Duration,
    /// Längsta väntetiden.
    pub max: Duration,
}

impl RetryPolicy {
    /// Ur `[http]`.
    pub fn from_config(http: &HttpConfig) -> Self {
        Self {
            max_retries: http.max_retries,
            initial: Duration::from_millis(http.backoff_initial_ms),
            max: Duration::from_millis(http.backoff_max_ms),
        }
    }

    /// Väntetid före omförsök nummer `attempt` (1-baserat).
    pub fn delay(&self, attempt: u32, retry_after: Option<Duration>) -> Duration {
        let exp = self
            .initial
            .saturating_mul(2u32.saturating_pow(attempt.saturating_sub(1)));
        let backoff = exp.min(self.max);
        match retry_after {
            Some(ra) => ra.min(self.max),
            None => backoff,
        }
    }
}

/// Statuskoder som försöks om.
pub fn is_retryable_status(status: StatusCode) -> bool {
    matches!(status.as_u16(), 429 | 502 | 503 | 504)
}

/// En HTTP-tjänst: klient, tidsgräns, omförsök och semafor.
#[derive(Debug, Clone)]
pub struct HttpService {
    name: String,
    client: reqwest::Client,
    retry: RetryPolicy,
    timeout: Duration,
    permits: Arc<Semaphore>,
    bearer: Option<Secret>,
}

/// Bygger en reqwest-klient med rustls (ring). Rötterna är Mozillas (`webpki-roots`,
/// inbyggda i binären så att `https://` fungerar i `FROM scratch`), plus certifikaten i
/// `SSL_CERT_FILE` (om satt) och `extra_ca` (`http.extra_ca_file`), båda PEM (WP10).
pub fn build_client(
    connect_timeout: Duration,
    extra_ca: Option<&Path>,
) -> Result<reqwest::Client, HttpError> {
    // Processens standardleverantör för rustls; ett andra anrop ger Err och ignoreras.
    let _ = ring_provider().install_default();
    let roots = root_store(extra_ca)?;
    let provider = Arc::new(ring_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| HttpError::Build(e.to_string()))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    reqwest::Client::builder()
        .connect_timeout(connect_timeout)
        .pool_idle_timeout(Duration::from_secs(30))
        .user_agent(concat!("docmirror/", env!("CARGO_PKG_VERSION")))
        .tls_backend_preconfigured(tls)
        .build()
        .map_err(|e| HttpError::Build(e.to_string()))
}

/// Rotcertifikaten: Mozillas, `SSL_CERT_FILE` och `extra_ca`. En angiven fil som inte
/// går att läsa eller saknar certifikat är ett fel (hellre än tyst misslyckad TLS).
pub fn root_store(extra_ca: Option<&Path>) -> Result<rustls::RootCertStore, HttpError> {
    let mut store = rustls::RootCertStore::empty();
    store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if let Some(file) = std::env::var_os("SSL_CERT_FILE").filter(|f| !f.is_empty()) {
        add_pem_file(&mut store, Path::new(&file), "SSL_CERT_FILE")?;
    }
    if let Some(file) = extra_ca {
        add_pem_file(&mut store, file, "http.extra_ca_file")?;
    }
    Ok(store)
}

fn add_pem_file(
    store: &mut rustls::RootCertStore,
    file: &Path,
    origin: &str,
) -> Result<usize, HttpError> {
    use rustls::pki_types::CertificateDer;
    use rustls::pki_types::pem::PemObject;
    let err = |m: String| HttpError::Build(format!("{origin} {}: {m}", file.display()));
    let mut added = 0;
    for cert in CertificateDer::pem_file_iter(file).map_err(|e| err(e.to_string()))? {
        let cert = cert.map_err(|e| err(e.to_string()))?;
        store.add(cert).map_err(|e| err(e.to_string()))?;
        added += 1;
    }
    if added == 0 {
        return Err(err("no PEM certificates found".to_owned()));
    }
    tracing::debug!(origin, file = %file.display(), added, "extra CA certificates loaded");
    Ok(added)
}

/// rustls med `ring`. Funktionen är markerad som föråldrad (saknar post-kvant-
/// nyckelutbyte), men alternativet `aws-lc-rs` är ett stort C-bibliotek som försvårar
/// det statiska musl-bygget. Tjänsterna nås över det interna nätverket med `http://`.
#[allow(deprecated)]
fn ring_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

impl HttpService {
    /// En ny tjänst.
    pub fn new(
        name: &str,
        http: &HttpConfig,
        timeout: Duration,
        max_concurrency: usize,
    ) -> Result<Self, HttpError> {
        let client = build_client(
            Duration::from_secs(http.connect_timeout_secs),
            http.extra_ca_file.as_deref(),
        )?;
        Ok(Self {
            name: name.to_owned(),
            client,
            retry: RetryPolicy::from_config(http),
            timeout,
            permits: Arc::new(Semaphore::new(max_concurrency.max(1))),
            bearer: None,
        })
    }

    /// Skickar `Authorization: Bearer <nyckel>` i varje anrop (WP10). `None` ändrar
    /// ingenting.
    pub fn with_bearer(mut self, key: Option<Secret>) -> Self {
        if key.is_some() {
            self.bearer = key;
        }
        self
    }

    /// Om tjänsten skickar en API-nyckel.
    pub fn has_bearer(&self) -> bool {
        self.bearer.is_some()
    }

    /// Tjänstens namn.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Klienten (för att bygga anrop).
    pub fn client(&self) -> &reqwest::Client {
        &self.client
    }

    /// Tidsgränsen per anrop.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Skickar ett anrop med omförsök. `build` anropas en gång per försök (en
    /// multipart-body kan inte klonas). Svar med en status som inte försöks om
    /// returneras som `Ok`, även 4xx/5xx; anroparen tolkar dem.
    pub async fn send<F>(&self, url: &str, build: F) -> Result<Response, HttpError>
    where
        F: Fn(&reqwest::Client) -> RequestBuilder,
    {
        self.send_with(url, self.retry, build).await
    }

    /// Som [`HttpService::send`] men med en egen omförsökspolicy.
    pub async fn send_with<F>(
        &self,
        url: &str,
        retry: RetryPolicy,
        build: F,
    ) -> Result<Response, HttpError>
    where
        F: Fn(&reqwest::Client) -> RequestBuilder,
    {
        let mut attempt = 0u32;
        loop {
            let result = {
                let _permit = self
                    .permits
                    .acquire()
                    .await
                    .map_err(|e| HttpError::Request {
                        service: self.name.clone(),
                        message: e.to_string(),
                    })?;
                let mut request = build(&self.client).timeout(self.timeout);
                if let Some(key) = &self.bearer {
                    request = request.bearer_auth(key.expose());
                }
                request.send().await
            };
            let (retry_after, why) = match result {
                Ok(resp) if is_retryable_status(resp.status()) && attempt < retry.max_retries => {
                    let ra = retry_after(&resp);
                    (ra, format!("HTTP {}", resp.status().as_u16()))
                }
                Ok(resp) => return Ok(resp),
                Err(e) if e.is_timeout() => {
                    return Err(HttpError::Timeout {
                        service: self.name.clone(),
                        url: url.to_owned(),
                        secs: self.timeout.as_secs(),
                    });
                }
                Err(e) if e.is_connect() => {
                    if attempt >= retry.max_retries {
                        return Err(HttpError::Unreachable {
                            service: self.name.clone(),
                            url: url.to_owned(),
                            message: error_chain(&e),
                        });
                    }
                    (None, format!("connect error: {}", error_chain(&e)))
                }
                Err(e) => {
                    return Err(HttpError::Request {
                        service: self.name.clone(),
                        message: error_chain(&e),
                    });
                }
            };
            attempt += 1;
            let delay = retry.delay(attempt, retry_after);
            tracing::warn!(
                service = self.name,
                url,
                attempt,
                max_retries = retry.max_retries,
                delay_ms = delay.as_millis() as u64,
                reason = why,
                "retrying HTTP request"
            );
            tokio::time::sleep(delay).await;
        }
    }
}

/// Läser svarskroppen med en övre gräns (granskningsfix 14): `Content-Length` över
/// gränsen avvisas direkt, annars läses kroppen i bitar och avbryts när gränsen
/// passeras, så att ett trasigt eller fientligt svar aldrig tas in helt i minnet.
pub async fn read_body_limited(
    service: &str,
    mut resp: Response,
    limit: u64,
) -> Result<bytes::Bytes, BodyError> {
    if let Some(len) = resp.content_length()
        && len > limit
    {
        return Err(BodyError::TooLarge { limit });
    }
    let mut buf = bytes::BytesMut::new();
    loop {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                if buf.len() as u64 + chunk.len() as u64 > limit {
                    return Err(BodyError::TooLarge { limit });
                }
                buf.extend_from_slice(&chunk);
            }
            Ok(None) => return Ok(buf.freeze()),
            Err(e) => {
                return Err(BodyError::Http(HttpError::Request {
                    service: service.to_owned(),
                    message: error_chain(&e),
                }));
            }
        }
    }
}

/// Fel vid läsning av en svarskropp.
#[derive(Debug, Error)]
pub enum BodyError {
    /// Överföringen avbröts.
    #[error(transparent)]
    Http(#[from] HttpError),
    /// Svaret är större än gränsen.
    #[error("response is larger than the limit of {limit} bytes")]
    TooLarge {
        /// Gränsen i byte.
        limit: u64,
    },
}

/// `Retry-After` i sekunder (HTTP-datum stöds inte).
fn retry_after(resp: &Response) -> Option<Duration> {
    resp.headers()
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
        .map(Duration::from_secs)
}

/// Felet och dess orsaker på en rad.
pub fn error_chain(e: &dyn std::error::Error) -> String {
    let mut s = e.to_string();
    let mut src = e.source();
    while let Some(inner) = src {
        let t = inner.to_string();
        if !s.contains(&t) {
            s.push_str(": ");
            s.push_str(&t);
        }
        src = inner.source();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nfr06_backoff_doubles_and_is_capped() {
        let p = RetryPolicy {
            max_retries: 5,
            initial: Duration::from_millis(500),
            max: Duration::from_millis(3000),
        };
        assert_eq!(p.delay(1, None), Duration::from_millis(500));
        assert_eq!(p.delay(2, None), Duration::from_millis(1000));
        assert_eq!(p.delay(3, None), Duration::from_millis(2000));
        assert_eq!(p.delay(4, None), Duration::from_millis(3000));
        assert_eq!(p.delay(40, None), Duration::from_millis(3000));
        assert_eq!(
            p.delay(1, Some(Duration::from_secs(2))),
            Duration::from_secs(2)
        );
        assert_eq!(
            p.delay(1, Some(Duration::from_secs(60))),
            Duration::from_millis(3000)
        );
    }

    #[test]
    fn nfr06_retryable_statuses() {
        for s in [429, 502, 503, 504] {
            assert!(is_retryable_status(StatusCode::from_u16(s).unwrap()));
        }
        for s in [200, 400, 413, 415, 422, 500] {
            assert!(!is_retryable_status(StatusCode::from_u16(s).unwrap()));
        }
    }

    #[test]
    fn nfr06_client_builds_without_system_certificates() {
        assert!(build_client(Duration::from_secs(1), None).is_ok());
        assert!(
            root_store(None).unwrap().len() > 100,
            "Mozilla roots are built in"
        );
        let missing = Path::new("/nonexistent/ca.pem");
        assert!(build_client(Duration::from_secs(1), Some(missing)).is_err());
    }
}
