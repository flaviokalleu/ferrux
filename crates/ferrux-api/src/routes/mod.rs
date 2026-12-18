mod audit;
mod events;
mod messages;

use std::sync::Arc;

use axum::Router;
use axum::http::header;
use axum::routing::{get, post};

use crate::error::ApiError;
use crate::state::AppState;

pub use messages::IDEMPOTENCY_HEADER;

const OPENAPI: &str = include_str!("../../openapi.json");

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/v1/messages", post(messages::send).get(messages::list))
        .route("/v1/messages/{id}", get(messages::get))
        .route("/v1/audit", get(audit::audit))
        .route("/v1/events", get(events::events))
        .route("/metrics", get(audit::metrics))
        .route("/v1/webhooks/failures", get(audit::webhook_failures))
        .route(
            "/healthz",
            get(|| async { axum::Json(serde_json::json!({ "status": "ok" })) }),
        )
        .route(
            "/v1/openapi.json",
            get(|| async { ([(header::CONTENT_TYPE, "application/json")], OPENAPI) }),
        )
        .route_layer(axum::middleware::from_fn(crate::metrics::route_layer))
        .fallback(|| async { ApiError::not_found() })
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::request_id::layer,
        ))
        .with_state(state)
}
