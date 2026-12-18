//! Entrega dos webhooks com reenvios limitados e espera exponencial. O evento
//! que esgota as tentativas vira `DeadLetter` para inspeção.

use std::time::Duration;

use axum::body::Bytes;
use http_body_util::Full;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use serde::Serialize;

use super::sign::{EVENT_ID_HEADER, SIGNATURE_HEADER, TIMESTAMP_HEADER, sign};
use crate::config::WebhookConfig;
use crate::state::now_unix;

const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(10);

/// Evento enviado ao webhook. Não leva o texto das mensagens.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct WebhookEvent {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub tenant: String,
    pub created_at: u64,
    pub data: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DeadLetter {
    pub event: WebhookEvent,
    pub attempts: u32,
    pub last_error: String,
}

pub type HttpsClient = Client<hyper_rustls::HttpsConnector<HttpConnector>, Full<Bytes>>;

#[expect(
    deprecated,
    reason = "mesmo provedor ring da biblioteca (docs/auditoria.md): sem troca de chaves \
              pós-quântica no TLS, risco aceito e documentado"
)]
pub fn client() -> HttpsClient {
    let https = hyper_rustls::HttpsConnectorBuilder::new()
        .with_provider_and_webpki_roots(rustls::crypto::ring::default_provider())
        .expect("raízes webpki embutidas")
        .https_or_http()
        .enable_http1()
        .build();
    Client::builder(TokioExecutor::new()).build(https)
}

async fn attempt(
    client: &HttpsClient,
    config: &WebhookConfig,
    event: &WebhookEvent,
    body: &Bytes,
) -> Result<(), String> {
    let timestamp = now_unix();
    let request = axum::http::Request::post(&config.url)
        .header("content-type", "application/json")
        .header(EVENT_ID_HEADER, &event.id)
        .header(TIMESTAMP_HEADER, timestamp)
        .header(SIGNATURE_HEADER, sign(&config.secret, timestamp, body))
        .body(Full::new(body.clone()))
        .map_err(|e| e.to_string())?;
    match tokio::time::timeout(ATTEMPT_TIMEOUT, client.request(request)).await {
        Err(_) => Err("tempo esgotado".into()),
        Ok(Err(e)) => Err(format!("falha de conexão: {e}")),
        Ok(Ok(response)) if response.status().is_success() => Ok(()),
        Ok(Ok(response)) => Err(format!("status {}", response.status().as_u16())),
    }
}

/// Tenta até `max_attempts` vezes; devolve o número de tentativas usadas.
pub async fn deliver(
    client: &HttpsClient,
    config: &WebhookConfig,
    event: WebhookEvent,
) -> Result<u32, Box<DeadLetter>> {
    let body = Bytes::from(serde_json::to_vec(&event).expect("evento serializa"));
    let attempts = config.max_attempts.max(1);
    let mut last_error = String::new();
    for n in 1..=attempts {
        match attempt(client, config, &event, &body).await {
            Ok(()) => return Ok(n),
            Err(error) => last_error = error,
        }
        if n < attempts {
            tokio::time::sleep(config.base_backoff.saturating_mul(1 << (n - 1).min(16))).await;
        }
    }
    Err(Box::new(DeadLetter {
        event,
        attempts,
        last_error,
    }))
}
