//! ID de requisição: aceita `x-request-id` válido ou gera um, devolve no
//! cabeçalho e o acrescenta ao corpo dos erros JSON.

use axum::body::Body;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;

pub const HEADER: &str = "x-request-id";
const MAX_ERROR_BODY: usize = 64 * 1024;

/// ID da requisição atual, disponível nas extensões.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestId(pub String);

fn generate() -> String {
    let mut bytes = [0u8; 12];
    getrandom::fill(&mut bytes).expect("gerador aleatório do sistema disponível");
    crate::hex::encode(&bytes)
}

fn valid(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub async fn layer(
    State(state): State<Arc<crate::state::AppState>>,
    mut request: Request,
    next: Next,
) -> Response {
    let started = Instant::now();
    let method = request.method().as_str().to_owned();
    let id = request
        .headers()
        .get(HEADER)
        .and_then(|v| v.to_str().ok())
        .filter(|v| valid(v))
        .map_or_else(generate, str::to_owned);
    request.extensions_mut().insert(RequestId(id.clone()));
    let response = next.run(request).await;
    let mut response = if response.status().is_client_error() || response.status().is_server_error()
    {
        with_request_id(response, &id).await
    } else {
        response
    };
    response
        .headers_mut()
        .insert(HEADER, HeaderValue::from_str(&id).expect("ID validado"));
    crate::metrics::record(&state.metrics, &method, &id, started, &response);
    response
}

async fn with_request_id(response: Response, id: &str) -> Response {
    let is_json = response
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|v| v.as_bytes().starts_with(b"application/json"));
    if !is_json {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, MAX_ERROR_BODY).await else {
        return Response::from_parts(parts, Body::empty());
    };
    let body = match serde_json::from_slice::<serde_json::Value>(&bytes) {
        Ok(mut value) => {
            if let Some(error) = value.get_mut("error").and_then(|e| e.as_object_mut()) {
                error.insert("request_id".to_owned(), id.into());
            }
            serde_json::to_vec(&value).unwrap_or_else(|_| bytes.to_vec())
        }
        Err(_) => bytes.to_vec(),
    };
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(body))
}
