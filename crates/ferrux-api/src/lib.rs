//! API HTTP do Ferrux: REST versionado em `/v1`, chaves com escopo por
//! cliente, limite de taxa, cota, idempotência, paginação, IDs de requisição,
//! auditoria e webhooks assinados com reenvio limitado.
//!
//! A biblioteca `ferrux` não depende desta crate.

#![forbid(unsafe_code)]

pub mod auth;
pub mod config;
pub mod error;
mod hex;
pub mod metrics;
pub mod rate_limit;
pub mod request_id;
mod routes;
pub mod state;
pub mod webhook;

pub use routes::{IDEMPOTENCY_HEADER, router};
