//! Autenticação por `Authorization: Bearer <chave>`, escopos e limite de taxa.

use std::sync::Arc;

use axum::extract::FromRequestParts;
use axum::http::header;
use axum::http::request::Parts;

use crate::config::{Scope, hash_key};
use crate::error::ApiError;
use crate::hex::constant_time_eq;
use crate::request_id::RequestId;
use crate::state::AppState;

/// Cliente autenticado da requisição atual.
#[derive(Debug, Clone)]
pub struct Caller {
    pub tenant: String,
    pub scopes: Vec<Scope>,
    pub request_id: String,
}

impl Caller {
    pub fn require(&self, scope: Scope) -> Result<(), ApiError> {
        if self.scopes.contains(&scope) {
            Ok(())
        } else {
            Err(ApiError::forbidden())
        }
    }
}

impl FromRequestParts<Arc<AppState>> for Caller {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, ApiError> {
        let secret = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or_else(ApiError::unauthorized)?;
        let hash = hash_key(secret);
        // Percorre todas as chaves para não revelar qual prefixo existe pelo tempo.
        let key = state.config.keys.iter().fold(None, |found, key| {
            if constant_time_eq(&key.hash, &hash) {
                Some(key)
            } else {
                found
            }
        });
        let key = key.ok_or_else(ApiError::unauthorized)?;
        state
            .lock()
            .rate
            .check(&key.tenant)
            .map_err(ApiError::rate_limited)?;
        let request_id = parts
            .extensions
            .get::<RequestId>()
            .map(|r| r.0.clone())
            .unwrap_or_default();
        Ok(Self {
            tenant: key.tenant.clone(),
            scopes: key.scopes.clone(),
            request_id,
        })
    }
}
