//! Auditoria e falhas definitivas de webhook, sempre do próprio cliente.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;

use crate::auth::Caller;
use crate::config::Scope;
use crate::error::ApiError;
use crate::state::{AppState, AuditEntry};
use crate::webhook::DeadLetter;

pub async fn audit(
    State(state): State<Arc<AppState>>,
    caller: Caller,
) -> Result<Json<Vec<AuditEntry>>, ApiError> {
    caller.require(Scope::Audit)?;
    let inner = state.lock();
    Ok(Json(
        inner
            .audit
            .iter()
            .filter(|e| e.tenant == caller.tenant)
            .cloned()
            .collect(),
    ))
}

pub async fn webhook_failures(
    State(state): State<Arc<AppState>>,
    caller: Caller,
) -> Result<Json<Vec<DeadLetter>>, ApiError> {
    caller.require(Scope::Audit)?;
    let inner = state.lock();
    Ok(Json(
        inner
            .dead_letters
            .iter()
            .filter(|d| d.event.tenant == caller.tenant)
            .cloned()
            .collect(),
    ))
}

pub async fn metrics(
    State(state): State<Arc<AppState>>,
    caller: Caller,
) -> Result<([(axum::http::HeaderName, &'static str); 1], String), ApiError> {
    caller.require(Scope::Metrics)?;
    let text = state.metrics.render(state.events.receiver_count());
    Ok((
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4",
        )],
        text,
    ))
}
