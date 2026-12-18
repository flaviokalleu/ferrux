//! Pacote de prekeys do nó `user` da resposta a `<iq xmlns="encrypt"><key>`
//! (whatsmeow `nodeToPreKeyBundle`, `nodeToPreKey`).

use crate::signal::PreKeyBundle;
use crate::{Content, Node};

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PreKeyError {
    /// O servidor respondeu com `<error>` para este usuário.
    ServerError,
    /// Campo ausente ou com tamanho errado.
    Invalid(&'static str),
}

impl std::fmt::Display for PreKeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ServerError => f.write_str("o servidor recusou o pedido de prekeys"),
            Self::Invalid(field) => write!(f, "campo {field} inválido no pacote de prekeys"),
        }
    }
}

impl std::error::Error for PreKeyError {}

fn child<'a>(node: &'a Node, tag: &str) -> Option<&'a Node> {
    match &node.content {
        Content::Nodes(children) => children.iter().find(|c| c.tag == tag),
        _ => None,
    }
}

fn bytes<const N: usize>(node: &Node, tag: &'static str) -> Result<[u8; N], PreKeyError> {
    match child(node, tag).map(|c| &c.content) {
        Some(Content::Bytes(b)) => b
            .as_slice()
            .try_into()
            .map_err(|_| PreKeyError::Invalid(tag)),
        _ => Err(PreKeyError::Invalid(tag)),
    }
}

/// `(id, chave)` de um nó `key` ou `skey`; o ID vem em 3 bytes big-endian.
fn prekey(node: &Node) -> Result<(u32, [u8; 32]), PreKeyError> {
    let [a, b, c] = bytes::<3>(node, "id")?;
    Ok((u32::from_be_bytes([0, a, b, c]), bytes(node, "value")?))
}

/// Converte o nó `user` em pacote de prekeys.
pub fn parse_prekey_bundle(user: &Node) -> Result<PreKeyBundle, PreKeyError> {
    if child(user, "error").is_some() {
        return Err(PreKeyError::ServerError);
    }
    let registration_id = u32::from_be_bytes(bytes(user, "registration")?);
    let keys = child(user, "keys").unwrap_or(user);
    let skey = child(keys, "skey").ok_or(PreKeyError::Invalid("skey"))?;
    let (signed_pre_key_id, signed_pre_key) = prekey(skey)?;
    Ok(PreKeyBundle {
        registration_id,
        identity_key: bytes(keys, "identity")?,
        signed_pre_key_id,
        signed_pre_key,
        signed_pre_key_signature: bytes(skey, "signature")?,
        pre_key: child(keys, "key").map(prekey).transpose()?,
    })
}
