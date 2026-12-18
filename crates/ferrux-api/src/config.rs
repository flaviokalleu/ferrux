//! Configuração por variáveis de ambiente. As chaves de API ficam só como
//! SHA-256; a chave em claro nunca é guardada.

use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::hex;

/// Permissão de uma chave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    MessagesWrite,
    MessagesRead,
    /// Auditoria e fila de webhooks com falha definitiva.
    Audit,
    /// `/metrics`: totais de todos os clientes, para quem opera o serviço.
    Metrics,
}

impl Scope {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "messages:write" => Some(Self::MessagesWrite),
            "messages:read" => Some(Self::MessagesRead),
            "audit" => Some(Self::Audit),
            "metrics" => Some(Self::Metrics),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub struct ApiKey {
    pub hash: [u8; 32],
    pub tenant: String,
    pub scopes: Vec<Scope>,
}

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiKey")
            .field("tenant", &self.tenant)
            .field("scopes", &self.scopes)
            .finish_non_exhaustive()
    }
}

impl ApiKey {
    /// Monta a entrada a partir da chave em claro (útil em testes e na CLI).
    pub fn from_secret(secret: &str, tenant: &str, scopes: &[Scope]) -> Self {
        Self {
            hash: hash_key(secret),
            tenant: tenant.to_owned(),
            scopes: scopes.to_vec(),
        }
    }
}

pub fn hash_key(secret: &str) -> [u8; 32] {
    Sha256::digest(secret.as_bytes()).into()
}

#[derive(Clone)]
pub struct WebhookConfig {
    pub url: String,
    pub secret: Vec<u8>,
    pub max_attempts: u32,
    pub base_backoff: Duration,
}

impl std::fmt::Debug for WebhookConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebhookConfig")
            .field("max_attempts", &self.max_attempts)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub keys: Vec<ApiKey>,
    /// Requisições por minuto por cliente.
    pub rate_per_minute: u32,
    /// Mensagens guardadas por cliente.
    pub quota_messages: usize,
    pub webhook: Option<WebhookConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    Missing(&'static str),
    Invalid(&'static str),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing(name) => write!(f, "variável {name} ausente"),
            Self::Invalid(name) => write!(f, "variável {name} inválida"),
        }
    }
}

impl std::error::Error for ConfigError {}

/// `cliente:escopo,escopo:sha256hex;...`
pub fn parse_keys(spec: &str) -> Result<Vec<ApiKey>, ConfigError> {
    let invalid = ConfigError::Invalid("FERRUX_API_KEYS");
    spec.split(';')
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| {
            // Os escopos têm ":" ("messages:read"): o cliente vai até o
            // primeiro ":" e o hash começa depois do último.
            let entry = entry.trim();
            let (Some((tenant, rest)), Some((_, hash))) =
                (entry.split_once(':'), entry.rsplit_once(':'))
            else {
                return Err(invalid.clone());
            };
            let scopes = rest
                .strip_suffix(hash)
                .and_then(|r| r.strip_suffix(':'))
                .ok_or(invalid.clone())?;
            let scopes = scopes
                .split(',')
                .map(Scope::parse)
                .collect::<Option<Vec<_>>>()
                .ok_or(invalid.clone())?;
            let hash = hex::decode(hash)
                .and_then(|h| h.try_into().ok())
                .ok_or(invalid.clone())?;
            if tenant.is_empty() {
                return Err(invalid.clone());
            }
            Ok(ApiKey {
                hash,
                tenant: tenant.to_owned(),
                scopes,
            })
        })
        .collect()
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let var = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
        let number = |name: &'static str, default: u64| match var(name) {
            Some(v) => v.parse::<u64>().map_err(|_| ConfigError::Invalid(name)),
            None => Ok(default),
        };
        let keys =
            parse_keys(&var("FERRUX_API_KEYS").ok_or(ConfigError::Missing("FERRUX_API_KEYS"))?)?;
        let webhook = match (var("FERRUX_WEBHOOK_URL"), var("FERRUX_WEBHOOK_SECRET")) {
            (Some(url), Some(secret)) => Some(WebhookConfig {
                url,
                secret: secret.into_bytes(),
                max_attempts: number("FERRUX_WEBHOOK_MAX_ATTEMPTS", 5)? as u32,
                base_backoff: Duration::from_millis(number("FERRUX_WEBHOOK_BACKOFF_MS", 1000)?),
            }),
            (None, None) => None,
            _ => {
                return Err(ConfigError::Invalid(
                    "FERRUX_WEBHOOK_URL/FERRUX_WEBHOOK_SECRET",
                ));
            }
        };
        Ok(Self {
            keys,
            rate_per_minute: number("FERRUX_RATE_PER_MINUTE", 120)? as u32,
            quota_messages: number("FERRUX_QUOTA_MESSAGES", 10_000)? as usize,
            webhook,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_chaves_com_escopos_que_contem_dois_pontos() {
        let hash = "ab".repeat(32);
        let keys = parse_keys(&format!(
            "a:messages:write,messages:read,audit:{hash}; b:audit:{hash}"
        ))
        .unwrap();
        assert_eq!(keys.len(), 2);
        assert_eq!(
            (keys[0].tenant.as_str(), keys[0].scopes.as_slice()),
            (
                "a",
                &[Scope::MessagesWrite, Scope::MessagesRead, Scope::Audit][..]
            )
        );
        assert_eq!(
            (keys[1].tenant.as_str(), keys[1].scopes.as_slice()),
            ("b", &[Scope::Audit][..])
        );
        assert_eq!(keys[0].hash, [0xab; 32]);
        for bad in [
            "a",
            "a:",
            "a:audit",
            ":audit:00",
            "a::00",
            &format!("a:messages:{hash}"),
            &format!("a:audit:{}", &hash[1..]),
        ] {
            assert!(parse_keys(bad).is_err(), "{bad}");
        }
    }
}
