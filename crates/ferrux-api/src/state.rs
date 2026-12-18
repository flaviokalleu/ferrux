//! Estado em memória da API, separado por cliente.
//!
//! shortcut: tudo em memória e perdido ao reiniciar; trocar pelo armazenamento
//! da fase 8 (traits + SQLite/Postgres) quando existir.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::Serialize;

use crate::config::Config;
use crate::rate_limit::RateLimiter;
use crate::webhook::{DeadLetter, HttpsClient, WebhookEvent, client};

/// Eventos guardados para assinantes lentos do WebSocket; quem passar disso perde a conexão.
const EVENT_BUFFER: usize = 256;

/// Mensagem aceita pela API e ainda não enviada: o envio depende de uma sessão
/// conectada, que exige conta autorizada.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct OutgoingMessage {
    pub id: String,
    pub to: String,
    pub text: String,
    pub status: &'static str,
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AuditEntry {
    pub at: u64,
    pub tenant: String,
    pub action: &'static str,
    pub target: String,
    pub request_id: String,
}

#[derive(Debug, Default)]
pub struct Tenant {
    pub messages: Vec<OutgoingMessage>,
    /// Chave de idempotência → (SHA-256 do corpo, ID da mensagem criada).
    pub idempotency: HashMap<String, ([u8; 32], String)>,
}

#[derive(Debug)]
pub struct Inner {
    pub tenants: HashMap<String, Tenant>,
    pub audit: Vec<AuditEntry>,
    pub rate: RateLimiter,
    pub dead_letters: Vec<DeadLetter>,
}

pub struct AppState {
    pub config: Config,
    pub inner: Mutex<Inner>,
    pub webhook_client: Option<HttpsClient>,
    /// Eventos de todos os clientes; cada assinante filtra os seus.
    pub events: tokio::sync::broadcast::Sender<WebhookEvent>,
    pub metrics: crate::metrics::Metrics,
}

impl AppState {
    pub fn new(config: Config) -> Self {
        let rate = RateLimiter::new(config.rate_per_minute);
        let webhook_client = config.webhook.as_ref().map(|_| client());
        let inner = Inner {
            tenants: HashMap::new(),
            audit: Vec::new(),
            rate,
            dead_letters: Vec::new(),
        };
        Self {
            config,
            inner: Mutex::new(inner),
            webhook_client,
            events: tokio::sync::broadcast::channel(EVENT_BUFFER).0,
            metrics: crate::metrics::Metrics::default(),
        }
    }

    /// Trava o estado; um pânico anterior com a trava não derruba a API.
    pub fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}
