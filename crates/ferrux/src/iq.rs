//! Consultas `<iq>` (whatsmeow `request.go`, `errors.go`): envelope e
//! leitura da resposta.

use crate::{AttrValue, Content, Jid, Node};

/// Servidor principal (`types.ServerJID`).
pub fn server_jid() -> Jid {
    Jid::Pair {
        user: None,
        server: "s.whatsapp.net".into(),
    }
}

/// `<iq id xmlns type="set|get" to>content</iq>`.
pub fn info_query(id: &str, xmlns: &str, set: bool, to: Jid, content: Content) -> Node {
    Node {
        tag: "iq".into(),
        attrs: vec![
            ("id".into(), AttrValue::Text(id.into())),
            ("xmlns".into(), AttrValue::Text(xmlns.into())),
            (
                "type".into(),
                AttrValue::Text(if set { "set" } else { "get" }.into()),
            ),
            ("to".into(), AttrValue::Jid(to)),
        ],
        content,
    }
}

fn attr_text<'a>(node: &'a Node, key: &str) -> Option<&'a str> {
    match node.attr(key)? {
        AttrValue::Text(value) => Some(value),
        AttrValue::Jid(_) => None,
    }
}

/// Erro devolvido pelo servidor num IQ (`<error code text/>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IqError {
    /// 401 `not-authorized` ou 403 `forbidden`: falta permissão (não é
    /// administrador, não participa do grupo).
    NotAllowed {
        code: u16,
    },
    /// 404 `item-not-found`.
    NotFound,
    /// 410 `gone`: convite revogado.
    Gone,
    /// 429 `rate-overlimit`.
    RateLimited,
    Other {
        code: u16,
        text: String,
    },
    /// Resposta que não é `<iq type="result|error">` com o mesmo ID.
    Malformed,
}

impl std::fmt::Display for IqError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAllowed { code } => write!(f, "sem permissão ({code})"),
            Self::NotFound => f.write_str("não encontrado (404)"),
            Self::Gone => f.write_str("convite revogado (410)"),
            Self::RateLimited => f.write_str("limite de requisições do servidor (429)"),
            Self::Other { code, text } => write!(f, "erro {code} {text}"),
            Self::Malformed => f.write_str("resposta de IQ inválida"),
        }
    }
}

impl std::error::Error for IqError {}

/// Confere a resposta do IQ `id` e devolve o nó de resultado.
pub fn iq_result<'a>(response: &'a Node, id: &str) -> Result<&'a Node, IqError> {
    if response.tag != "iq" || attr_text(response, "id") != Some(id) {
        return Err(IqError::Malformed);
    }
    match attr_text(response, "type") {
        Some("result") => Ok(response),
        Some("error") => {
            let error = match &response.content {
                Content::Nodes(nodes) => nodes.iter().find(|c| c.tag == "error"),
                _ => None,
            };
            let code = error
                .and_then(|e| attr_text(e, "code"))
                .and_then(|c| c.parse().ok())
                .unwrap_or(0);
            let text = error
                .and_then(|e| attr_text(e, "text"))
                .unwrap_or_default()
                .to_owned();
            Err(match code {
                401 | 403 => IqError::NotAllowed { code },
                404 => IqError::NotFound,
                410 => IqError::Gone,
                429 => IqError::RateLimited,
                _ => IqError::Other { code, text },
            })
        }
        _ => Err(IqError::Malformed),
    }
}
