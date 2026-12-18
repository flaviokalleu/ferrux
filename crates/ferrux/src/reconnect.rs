//! Decisão de reconexão a partir de `stream:error` e `failure`
//! (whatsmeow `connectionevents.go`, `types/events` `ConnectFailureReason`)
//! e espera exponencial com aleatoriedade e limites.

use std::time::Duration;

use crate::{AttrValue, Content, Node};

/// O que fazer depois que a conexão caiu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Disconnect {
    /// `515`: o servidor pede reinício logo após o login.
    RestartNow,
    /// Falha transitória (`503`, `500`, queda de rede): reconectar com espera.
    Retry,
    /// Sessão encerrada no celular ou banida (`401`, `403`, `406`): apagar a
    /// sessão local e não reconectar.
    LoggedOut,
    /// Outra conexão assumiu esta sessão (`conflict type="replaced"`).
    Replaced,
    /// `405`: a versão do cliente precisa ser atualizada.
    ClientOutdated,
    /// `402`: banimento temporário; não reconectar.
    TempBanned,
    /// Outro código não tratado: não reconectar às cegas.
    Stop { code: u16 },
}

impl Disconnect {
    pub fn should_reconnect(self) -> bool {
        matches!(self, Self::RestartNow | Self::Retry)
    }
}

fn text_attr<'a>(node: &'a Node, key: &str) -> Option<&'a str> {
    match node.attr(key) {
        Some(AttrValue::Text(text)) => Some(text),
        _ => None,
    }
}

fn code_attr(node: &Node, key: &str) -> u16 {
    text_attr(node, key)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0)
}

fn from_failure_code(code: u16) -> Disconnect {
    match code {
        401 | 403 | 406 => Disconnect::LoggedOut,
        402 => Disconnect::TempBanned,
        405 => Disconnect::ClientOutdated,
        500 | 503 => Disconnect::Retry,
        _ => Disconnect::Stop { code },
    }
}

/// Classifica um `<stream:error>`.
pub fn classify_stream_error(node: &Node) -> Disconnect {
    let code = code_attr(node, "code");
    let conflict = match &node.content {
        Content::Nodes(children) => children
            .iter()
            .find(|c| c.tag == "conflict")
            .and_then(|c| text_attr(c, "type")),
        _ => None,
    };
    match (code, conflict) {
        (515, _) => Disconnect::RestartNow,
        (401, Some("device_removed")) => Disconnect::LoggedOut,
        (_, Some("replaced")) => Disconnect::Replaced,
        (503, _) => Disconnect::Retry,
        _ => Disconnect::Stop { code },
    }
}

/// Classifica um `<failure reason="...">` recebido no login.
pub fn classify_connect_failure(node: &Node) -> Disconnect {
    from_failure_code(code_attr(node, "reason"))
}

/// Espera exponencial: `base * 2^tentativa`, limitada por `max`, com
/// aleatoriedade "equal jitter" (metade fixa, metade sorteada).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backoff {
    pub base: Duration,
    pub max: Duration,
    /// Tentativas seguidas antes de desistir; `None` para não desistir.
    pub max_attempts: Option<u32>,
}

impl Default for Backoff {
    fn default() -> Self {
        Self {
            base: Duration::from_secs(1),
            max: Duration::from_secs(120),
            max_attempts: Some(30),
        }
    }
}

impl Backoff {
    /// Espera antes da tentativa `attempt` (0 = primeira nova tentativa).
    /// `random` é um valor uniforme qualquer; `None` quando acabaram as tentativas.
    pub fn delay(&self, attempt: u32, random: u64) -> Option<Duration> {
        if self.max_attempts.is_some_and(|max| attempt >= max) {
            return None;
        }
        let factor = 1u32.checked_shl(attempt.min(31)).unwrap_or(u32::MAX);
        let ceiling = self.base.saturating_mul(factor).min(self.max);
        let half = ceiling / 2;
        let spread = (ceiling - half).as_nanos() as u64;
        let jitter = if spread == 0 {
            0
        } else {
            random % (spread + 1)
        };
        Some(half + Duration::from_nanos(jitter))
    }
}
