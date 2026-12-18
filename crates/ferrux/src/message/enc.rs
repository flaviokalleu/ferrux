//! Nó `enc`: `<enc v="2" type="pkmsg|msg|skmsg">bytes</enc>`.

use crate::signal::Encrypted;
use crate::{AttrValue, Content, Node};

const ENC_VERSION: &str = "2";

/// Tipo do conteúdo cifrado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncKind {
    PreKey,
    Whisper,
    SenderKey,
}

/// Conteúdo de um nó `enc` recebido.
#[derive(Clone, PartialEq, Eq)]
pub struct EncPayload {
    pub kind: EncKind,
    pub version: u8,
    pub ciphertext: Vec<u8>,
}

impl std::fmt::Debug for EncPayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EncPayload")
            .field("kind", &self.kind)
            .field("version", &self.version)
            .field("len", &self.ciphertext.len())
            .finish()
    }
}

/// Nó `enc` de uma mensagem 1:1 cifrada.
pub fn enc_node(encrypted: &Encrypted) -> Node {
    Node {
        tag: "enc".to_owned(),
        attrs: vec![
            ("v".to_owned(), AttrValue::Text(ENC_VERSION.to_owned())),
            (
                "type".to_owned(),
                AttrValue::Text(encrypted.enc_type().to_owned()),
            ),
        ],
        content: Content::Bytes(encrypted.bytes().to_vec()),
    }
}

/// Lê um nó `enc`; `None` se não for um `enc` reconhecido.
pub fn parse_enc(node: &Node) -> Option<EncPayload> {
    if node.tag != "enc" {
        return None;
    }
    let text = |key| match node.attr(key) {
        Some(AttrValue::Text(t)) => Some(t.as_str()),
        _ => None,
    };
    let kind = match text("type")? {
        "pkmsg" => EncKind::PreKey,
        "msg" => EncKind::Whisper,
        "skmsg" => EncKind::SenderKey,
        _ => return None,
    };
    let version = text("v").and_then(|v| v.parse().ok())?;
    let Content::Bytes(ciphertext) = &node.content else {
        return None;
    };
    Some(EncPayload {
        kind,
        version,
        ciphertext: ciphertext.clone(),
    })
}
