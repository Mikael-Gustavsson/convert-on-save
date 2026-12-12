//! Väckning och sömn av modelltjänsterna (`ModelGate`, WP11.2).
//!
//! Med backend `vllm-sleep` (`[vlm.gate]`, `[svg.gate]`, `--model-gate`) väcker
//! `docmirror` `granite-vlm` respektive `svg-worker` innan den skickar arbete till dem, och
//! söver dem efter `idle_secs` utan anrop. vLLM:s sömnläge kräver `--enable-sleep-mode`
//! och `VLLM_SERVER_DEV_MODE=1` i tjänsten och finns bara på GPU
//! (`docs/utredning-bevakning.md` 4.1, beslut 0120).
//!
//! - **Väckning** ([`ModelGate::ensure_ready`]): `GET /is_sleeping`; sover tjänsten,
//!   `POST /wake_up` och sedan `GET /is_sleeping` tills den är vaken, högst
//!   `wake_timeout_secs`. Annars ett fel, som anroparen gör om till `needs_retry`.
//!   Väckningar och sövningar går en i taget (ett lås per tjänst).
//! - **Pågående arbete:** `ensure_ready` ger en [`GateGuard`] som hålls under hela anropet
//!   (för VLM hela Docling-anropet, eftersom Docling anropar `granite-vlm` direkt). Tjänsten
//!   söves aldrig medan någon guard lever.
//! - **Sömn:** när den sista guarden släpps startar en tomgångstimer. Har ingen ny guard
//!   tagits när den går ut skickas `POST /sleep?level=1&mode=wait` (nivå 1: vikterna till
//!   CPU-RAM, KV-cachen släpps; `wait` låter pågående anrop bli klara). `convert
//!   --sleep-after` söver direkt efter körningen ([`ModelGate::sleep_now`]).
//! - Tillståndet läses alltid från tjänsten och cachas inte, så att två processer
//!   (`watch` och en `convert` för hand) inte litar på ett inaktuellt tillstånd.
//!
//! Basadressen är tjänstens URL utan `/v1` (`vlm.url`, `svg.url`), eftersom vLLM lägger
//! sömn-API:t i roten.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;
use thiserror::Error;

use crate::clients::http::{HttpError, HttpService, error_chain};
use crate::config::{Config, GateBackend, GateConfig, HttpConfig, Secret};

/// Hur ofta `GET /is_sleeping` frågas under väckningen.
const WAKE_POLL: Duration = Duration::from_millis(200);

/// Fel vid väckning eller sömn.
#[derive(Debug, Error)]
pub enum GateError {
    /// Tjänsten kunde inte nås.
    #[error(transparent)]
    Http(#[from] HttpError),
    /// Tjänsten svarade med fel status (t.ex. 404 utan `VLLM_SERVER_DEV_MODE=1`).
    #[error("{service} answered HTTP {status} to {path}")]
    Status {
        /// Tjänstens namn.
        service: String,
        /// Anropad väg.
        path: String,
        /// HTTP-status.
        status: u16,
    },
    /// Svaret på `GET /is_sleeping` gick inte att tolka.
    #[error("{service} returned an invalid answer to GET /is_sleeping: {message}")]
    Invalid {
        /// Tjänstens namn.
        service: String,
        /// Orsak.
        message: String,
    },
    /// Tjänsten vaknade inte i tid.
    #[error("{service} did not wake up within {secs} s")]
    WakeTimeout {
        /// Tjänstens namn.
        service: String,
        /// Tidsgränsen.
        secs: u64,
    },
}

#[derive(Debug, Deserialize)]
struct IsSleeping {
    is_sleeping: bool,
}

#[derive(Debug, Default)]
struct GateState {
    /// Antal levande guards.
    in_flight: usize,
    /// Räknas upp vid varje ny guard; tomgångstimern söver bara om den är oförändrad.
    generation: u64,
}

/// Väckning och sömn av en modelltjänst.
#[derive(Debug)]
pub struct ModelGate {
    backend: GateBackend,
    http: HttpService,
    root: String,
    idle: Duration,
    wake_timeout: Duration,
    state: Mutex<GateState>,
    control: tokio::sync::Mutex<()>,
}

/// Hålls under ett anrop till tjänsten; tjänsten söves inte medan den lever.
#[derive(Debug)]
pub struct GateGuard {
    gate: Arc<ModelGate>,
}

impl Drop for GateGuard {
    fn drop(&mut self) {
        self.gate.release();
    }
}

/// Tjänstens rot: `url` utan avslutande `/` och `/v1`.
pub fn root_url(url: &str) -> String {
    let u = url.trim_end_matches('/');
    u.strip_suffix("/v1").unwrap_or(u).to_owned()
}

impl ModelGate {
    /// En gate för tjänsten `service` på `url` (med eller utan `/v1`).
    pub fn new(
        service: &str,
        url: &str,
        gate: &GateConfig,
        http: &HttpConfig,
        api_key: Option<Secret>,
    ) -> Result<Arc<Self>, HttpError> {
        let wake_timeout = Duration::from_secs(gate.wake_timeout_secs.max(1));
        let http = HttpService::new(service, http, wake_timeout, 1)?.with_bearer(api_key);
        Ok(Arc::new(Self {
            backend: gate.backend,
            http,
            root: root_url(url),
            idle: Duration::from_secs(gate.idle_secs),
            wake_timeout,
            state: Mutex::new(GateState::default()),
            control: tokio::sync::Mutex::new(()),
        }))
    }

    /// Gaten för `granite-vlm`, om VLM är påslagen och `vlm.gate.backend` inte är `none`.
    pub fn vlm(config: &Config) -> Result<Option<Arc<Self>>, HttpError> {
        if !config.vlm.enabled || config.vlm.gate.backend == GateBackend::None {
            return Ok(None);
        }
        Self::new(
            "granite-vlm",
            &config.vlm.url,
            &config.vlm.gate,
            &config.http,
            config.vlm.api_key.clone(),
        )
        .map(Some)
    }

    /// Gaten för `svg-worker`, om SVG är påslagen och `svg.gate.backend` inte är `none`.
    pub fn svg(config: &Config) -> Result<Option<Arc<Self>>, HttpError> {
        if !config.svg.enabled || config.svg.gate.backend == GateBackend::None {
            return Ok(None);
        }
        Self::new(
            "svg-worker",
            &config.svg.url,
            &config.svg.gate,
            &config.http,
            config.svg.api_key.clone(),
        )
        .map(Some)
    }

    /// Tjänstens namn.
    pub fn service(&self) -> &str {
        self.http.name()
    }

    /// Antal levande guards (för tester och loggning).
    pub fn in_flight(&self) -> usize {
        self.lock_state().in_flight
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, GateState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn active(&self) -> bool {
        self.backend != GateBackend::None
    }

    /// Ser till att tjänsten är vaken och ger en guard som hålls under anropet.
    pub async fn ensure_ready(self: &Arc<Self>) -> Result<GateGuard, GateError> {
        {
            let mut s = self.lock_state();
            s.in_flight += 1;
            s.generation += 1;
        }
        // Släpps guarden vid fel räknas den ned igen.
        let guard = GateGuard { gate: self.clone() };
        if !self.active() || !self.is_sleeping().await? {
            return Ok(guard);
        }
        let _control = self.control.lock().await;
        self.wake().await?;
        Ok(guard)
    }

    /// Söver tjänsten nu om inget anrop pågår. `Ok(true)` om den söverts.
    pub async fn sleep_now(&self) -> Result<bool, GateError> {
        if !self.active() {
            return Ok(false);
        }
        let _control = self.control.lock().await;
        if self.in_flight() > 0 || self.is_sleeping().await? {
            return Ok(false);
        }
        self.sleep().await?;
        Ok(true)
    }

    /// Tomgångstimern: söver bara om ingen guard tagits sedan timern startade.
    async fn sleep_if_idle(&self, generation: u64) {
        let _control = self.control.lock().await;
        {
            let s = self.lock_state();
            if s.in_flight > 0 || s.generation != generation {
                return;
            }
        }
        let result = match self.is_sleeping().await {
            Ok(true) => return,
            Ok(false) => self.sleep().await,
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            tracing::warn!(service = self.service(), error = %e, "cannot put model service to sleep");
        }
    }

    fn release(self: &Arc<Self>) {
        let generation = {
            let mut s = self.lock_state();
            s.in_flight = s.in_flight.saturating_sub(1);
            if s.in_flight > 0 {
                return;
            }
            s.generation
        };
        if !self.active() || self.idle.is_zero() {
            return;
        }
        // Utanför en tokio-körtid (bara i tester) finns ingen timer.
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let gate = self.clone();
            handle.spawn(async move {
                tokio::time::sleep(gate.idle).await;
                gate.sleep_if_idle(generation).await;
            });
        }
    }

    async fn is_sleeping(&self) -> Result<bool, GateError> {
        let url = format!("{}/is_sleeping", self.root);
        let resp = self
            .http
            .send(&url, |c| c.get(&url).timeout(Duration::from_secs(10)))
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(self.status_error("GET /is_sleeping", status.as_u16()));
        }
        let body = resp.bytes().await.map_err(|e| HttpError::Request {
            service: self.service().to_owned(),
            message: error_chain(&e),
        })?;
        serde_json::from_slice::<IsSleeping>(&body)
            .map(|v| v.is_sleeping)
            .map_err(|e| GateError::Invalid {
                service: self.service().to_owned(),
                message: e.to_string(),
            })
    }

    async fn post(&self, path: &str) -> Result<(), GateError> {
        let url = format!("{}{path}", self.root);
        let resp = self.http.send(&url, |c| c.post(&url)).await?;
        let status = resp.status();
        if status.is_success() {
            Ok(())
        } else {
            Err(self.status_error(&format!("POST {path}"), status.as_u16()))
        }
    }

    fn status_error(&self, path: &str, status: u16) -> GateError {
        GateError::Status {
            service: self.service().to_owned(),
            path: path.to_owned(),
            status,
        }
    }

    /// Väcker tjänsten (anroparen håller kontrollåset).
    async fn wake(&self) -> Result<(), GateError> {
        if !self.is_sleeping().await? {
            return Ok(());
        }
        let started = Instant::now();
        tracing::info!(service = self.service(), "waking model service");
        self.post("/wake_up").await?;
        loop {
            if !self.is_sleeping().await? {
                tracing::info!(
                    service = self.service(),
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    "model service is awake"
                );
                return Ok(());
            }
            if started.elapsed() >= self.wake_timeout {
                return Err(GateError::WakeTimeout {
                    service: self.service().to_owned(),
                    secs: self.wake_timeout.as_secs(),
                });
            }
            tokio::time::sleep(WAKE_POLL).await;
        }
    }

    /// Söver tjänsten (anroparen håller kontrollåset).
    async fn sleep(&self) -> Result<(), GateError> {
        self.post("/sleep?level=1&mode=wait").await?;
        tracing::info!(service = self.service(), "model service put to sleep");
        Ok(())
    }
}

/// Söver alla gates (`convert --sleep-after`); fel loggas som varningar.
pub async fn sleep_all(gates: &[Arc<ModelGate>]) {
    for gate in gates {
        match gate.sleep_now().await {
            Ok(_) => {}
            Err(e) => {
                tracing::warn!(service = gate.service(), error = %e, "cannot put model service to sleep");
            }
        }
    }
}

#[cfg(test)]
mod tests;
