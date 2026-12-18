//! `/v1/messages`: enfileira e consulta mensagens do próprio cliente.

use std::sync::Arc;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::auth::Caller;
use crate::config::Scope;
use crate::error::ApiError;
use crate::state::{AppState, AuditEntry, OutgoingMessage, now_unix};
use crate::webhook::{WebhookEvent, deliver};

pub const IDEMPOTENCY_HEADER: &str = "idempotency-key";
const MAX_TEXT_CHARS: usize = 4096;
const MAX_PAGE: usize = 100;
const DEFAULT_PAGE: usize = 50;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SendRequest {
    pub to: String,
    pub text: String,
}

#[derive(Debug, Deserialize)]
pub struct PageQuery {
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Page {
    pub data: Vec<OutgoingMessage>,
    pub next_cursor: Option<String>,
}

fn validate(request: &SendRequest) -> Result<(), ApiError> {
    // Número E.164 sem o "+": 8 a 15 dígitos.
    if !(8..=15).contains(&request.to.len()) || !request.to.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ApiError::invalid(
            "`to` deve ter de 8 a 15 dígitos (E.164 sem +)",
        ));
    }
    let chars = request.text.chars().count();
    if chars == 0 || chars > MAX_TEXT_CHARS {
        return Err(ApiError::invalid(format!(
            "`text` deve ter de 1 a {MAX_TEXT_CHARS} caracteres"
        )));
    }
    Ok(())
}

fn idempotency_key(headers: &HeaderMap) -> Result<Option<String>, ApiError> {
    let Some(value) = headers.get(IDEMPOTENCY_HEADER) else {
        return Ok(None);
    };
    let key = value
        .to_str()
        .ok()
        .filter(|k| (1..=128).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_graphic()));
    key.map(|k| Some(k.to_owned()))
        .ok_or_else(|| ApiError::invalid("Idempotency-Key inválida"))
}

fn new_id() -> String {
    let mut bytes = [0u8; 12];
    getrandom::fill(&mut bytes).expect("gerador aleatório do sistema disponível");
    format!("msg_{}", crate::hex::encode(&bytes))
}

pub async fn send(
    State(state): State<Arc<AppState>>,
    caller: Caller,
    headers: HeaderMap,
    body: Result<Json<SendRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<OutgoingMessage>), ApiError> {
    caller.require(Scope::MessagesWrite)?;
    let Json(request) = body.map_err(|e| ApiError::invalid(e.body_text()))?;
    validate(&request)?;
    let key = idempotency_key(&headers)?;
    let fingerprint: [u8; 32] =
        Sha256::digest(serde_json::to_vec(&request).expect("serializa")).into();

    let message = {
        let mut inner = state.lock();
        let tenant = inner.tenants.entry(caller.tenant.clone()).or_default();
        if let Some(key) = &key
            && let Some((previous, id)) = tenant.idempotency.get(key)
        {
            if *previous != fingerprint {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "idempotency_conflict",
                    "a chave já foi usada com outro corpo",
                ));
            }
            let existing = tenant
                .messages
                .iter()
                .find(|m| &m.id == id)
                .cloned()
                .ok_or_else(ApiError::not_found)?;
            return Ok((StatusCode::OK, Json(existing)));
        }
        if tenant.messages.len() >= state.config.quota_messages {
            return Err(ApiError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "quota_exceeded",
                "cota de mensagens do cliente atingida",
            ));
        }
        let message = OutgoingMessage {
            id: new_id(),
            to: request.to,
            text: request.text,
            status: "queued",
            created_at: now_unix(),
        };
        tenant.messages.push(message.clone());
        if let Some(key) = key {
            tenant
                .idempotency
                .insert(key, (fingerprint, message.id.clone()));
        }
        inner.audit.push(AuditEntry {
            at: message.created_at,
            tenant: caller.tenant.clone(),
            action: "message.queued",
            target: message.id.clone(),
            request_id: caller.request_id.clone(),
        });
        message
    };

    let event = WebhookEvent {
        id: format!("evt_{}", &message.id[4..]),
        kind: "message.queued",
        tenant: caller.tenant,
        created_at: message.created_at,
        data: serde_json::json!({ "id": message.id, "to": message.to, "status": message.status }),
    };
    // Sem assinantes, o envio falha e o evento só segue para o webhook.
    let _ = state.events.send(event.clone());
    if let (Some(config), Some(client)) =
        (state.config.webhook.clone(), state.webhook_client.clone())
    {
        let state = state.clone();
        tokio::spawn(async move {
            match deliver(&client, &config, event).await {
                Ok(_) => state.metrics.webhook("delivered"),
                Err(dead) => {
                    state.metrics.webhook("dead_letter");
                    state.lock().dead_letters.push(*dead);
                }
            }
        });
    }
    Ok((StatusCode::CREATED, Json(message)))
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    caller: Caller,
    query: Result<Query<PageQuery>, axum::extract::rejection::QueryRejection>,
) -> Result<Json<Page>, ApiError> {
    caller.require(Scope::MessagesRead)?;
    let Query(query) = query.map_err(|e| ApiError::invalid(e.body_text()))?;
    let limit = query.limit.unwrap_or(DEFAULT_PAGE);
    if !(1..=MAX_PAGE).contains(&limit) {
        return Err(ApiError::invalid(format!(
            "`limit` deve estar entre 1 e {MAX_PAGE}"
        )));
    }
    let start = match query.cursor {
        Some(cursor) => cursor
            .parse::<usize>()
            .map_err(|_| ApiError::invalid("`cursor` inválido"))?,
        None => 0,
    };
    let inner = state.lock();
    let messages = inner
        .tenants
        .get(&caller.tenant)
        .map_or(&[][..], |t| &t.messages[..]);
    let data: Vec<_> = messages.iter().skip(start).take(limit).cloned().collect();
    let end = start.saturating_add(data.len());
    let next_cursor = (end < messages.len()).then(|| end.to_string());
    Ok(Json(Page { data, next_cursor }))
}

pub async fn get(
    State(state): State<Arc<AppState>>,
    caller: Caller,
    Path(id): Path<String>,
) -> Result<Json<OutgoingMessage>, ApiError> {
    caller.require(Scope::MessagesRead)?;
    let inner = state.lock();
    let tenant = inner
        .tenants
        .get(&caller.tenant)
        .ok_or_else(ApiError::not_found)?;
    tenant
        .messages
        .iter()
        .find(|m| m.id == id)
        .cloned()
        .map(Json)
        .ok_or_else(ApiError::not_found)
}
