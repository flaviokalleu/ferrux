use std::collections::HashMap;
use std::fmt;
use std::sync::OnceLock;

use super::decoder::{
    AD_JID, BINARY_8, BINARY_20, BINARY_32, DICTIONARY_0, FB_JID, HEX_8, INTEROP_JID, JID_PAIR,
    LIST_8, LIST_16, LIST_EMPTY, NIBBLE_8,
};
use super::tokens::{DOUBLE_BYTE, SINGLE_BYTE};
use super::{AttrValue, Content, Jid, Node};

/// Maior texto compactável em nibble ou hex (7 bits de bytes, 2 caracteres por byte).
const PACKED_MAX_CHARS: usize = 127;

/// Falhas ao codificar um nó para envio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EncodeError {
    /// Tag vazia: o decodificador do outro lado a recusaria.
    EmptyTag,
    /// Lista maior que `LIST_16` comporta.
    ListTooLarge { len: usize },
    /// Bytes maiores que `BINARY_32` comporta.
    BinaryTooLarge { len: usize },
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyTag => f.write_str("nó com tag vazia"),
            Self::ListTooLarge { len } => write!(f, "lista com {len} itens acima de 65535"),
            Self::BinaryTooLarge { len } => write!(f, "{len} bytes acima do limite de 2^32 - 1"),
        }
    }
}

impl std::error::Error for EncodeError {}

/// Codifica um nó no formato binário, sem o byte de formato.
///
/// Regras de escolha (whatsmeow `binary/encoder.go`, Zapo `encoder.ts`): token de
/// um byte, token de dois bytes, nibble, hex e por fim UTF-8 com tamanho.
pub fn encode_node(node: &Node) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::new();
    write_node(node, &mut out)?;
    Ok(out)
}

fn write_node(node: &Node, out: &mut Vec<u8>) -> Result<(), EncodeError> {
    if node.tag.is_empty() {
        return Err(EncodeError::EmptyTag);
    }
    let has_content = !matches!(node.content, Content::None);
    write_list_size(1 + node.attrs.len() * 2 + usize::from(has_content), out)?;
    write_string(&node.tag, out)?;
    for (key, value) in &node.attrs {
        write_string(key, out)?;
        match value {
            AttrValue::Text(text) => write_string(text, out)?,
            AttrValue::Jid(jid) => write_jid(jid, out)?,
        }
    }
    match &node.content {
        Content::None => {}
        Content::Text(text) => write_string(text, out)?,
        Content::Bytes(bytes) => write_binary(bytes, out)?,
        Content::Jid(jid) => write_jid(jid, out)?,
        Content::Nodes(nodes) => {
            write_list_size(nodes.len(), out)?;
            for child in nodes {
                write_node(child, out)?;
            }
        }
    }
    Ok(())
}

fn write_list_size(size: usize, out: &mut Vec<u8>) -> Result<(), EncodeError> {
    if let Ok(size) = u8::try_from(size) {
        out.extend_from_slice(&[LIST_8, size]);
    } else if let Ok(size) = u16::try_from(size) {
        out.push(LIST_16);
        out.extend_from_slice(&size.to_be_bytes());
    } else {
        return Err(EncodeError::ListTooLarge { len: size });
    }
    Ok(())
}

fn write_binary(bytes: &[u8], out: &mut Vec<u8>) -> Result<(), EncodeError> {
    let len = bytes.len();
    if let Ok(len) = u8::try_from(len) {
        out.extend_from_slice(&[BINARY_8, len]);
    } else if len < 1 << 20 {
        out.push(BINARY_20);
        out.extend_from_slice(&(len as u32).to_be_bytes()[1..]);
    } else if let Ok(len) = u32::try_from(len) {
        out.push(BINARY_32);
        out.extend_from_slice(&len.to_be_bytes());
    } else {
        return Err(EncodeError::BinaryTooLarge { len });
    }
    out.extend_from_slice(bytes);
    Ok(())
}

/// Índice reverso dos tokens: texto → (dicionário, índice); dicionário `None`
/// para tokens de um byte.
fn token_index() -> &'static HashMap<&'static str, (Option<u8>, u8)> {
    static INDEX: OnceLock<HashMap<&'static str, (Option<u8>, u8)>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut index = HashMap::new();
        for (dict, tokens) in (0u8..).zip(DOUBLE_BYTE.iter()) {
            for (i, token) in (0u8..=255).zip(tokens.iter()) {
                index.insert(*token, (Some(dict), i));
            }
        }
        // Tokens de um byte têm prioridade; o índice 0 não é token.
        for (i, token) in (0u8..).zip(SINGLE_BYTE.iter()).skip(1) {
            index.insert(*token, (None, i));
        }
        index
    })
}

fn write_string(text: &str, out: &mut Vec<u8>) -> Result<(), EncodeError> {
    match token_index().get(text) {
        Some((None, i)) => out.push(*i),
        Some((Some(dict), i)) => out.extend_from_slice(&[DICTIONARY_0 + dict, *i]),
        None => match packed_kind(text) {
            Some(kind) => write_packed(text, kind, out),
            None => write_binary(text.as_bytes(), out)?,
        },
    }
    Ok(())
}

/// Nibble aceita 0-9, '-' e '.'; hex aceita 0-9 e A-F. Só dígitos ficam em nibble.
fn packed_kind(text: &str) -> Option<u8> {
    if text.is_empty() || text.len() > PACKED_MAX_CHARS {
        return None;
    }
    let bytes = text.as_bytes();
    if bytes
        .iter()
        .all(|b| b.is_ascii_digit() || *b == b'-' || *b == b'.')
    {
        Some(NIBBLE_8)
    } else if bytes
        .iter()
        .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(b))
    {
        Some(HEX_8)
    } else {
        None
    }
}

fn nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'-' => 10,
        b'.' => 11,
        _ => byte - b'A' + 10,
    }
}

/// Tamanho ímpar marca o bit 7 e completa o último byte com 0xF.
fn write_packed(text: &str, kind: u8, out: &mut Vec<u8>) {
    let bytes = text.as_bytes();
    let odd = bytes.len() % 2 == 1;
    let count = bytes.len().div_ceil(2) as u8;
    out.extend_from_slice(&[kind, count | if odd { 0x80 } else { 0 }]);
    for pair in bytes.chunks(2) {
        let low = pair.get(1).map_or(0x0F, |b| nibble(*b));
        out.push(nibble(pair[0]) << 4 | low);
    }
}

fn write_jid(jid: &Jid, out: &mut Vec<u8>) -> Result<(), EncodeError> {
    match jid {
        Jid::Pair { user, server } => {
            out.push(JID_PAIR);
            match user {
                Some(user) => write_string(user, out)?,
                None => out.push(LIST_EMPTY),
            }
            write_string(server, out)?;
        }
        Jid::Device {
            user,
            domain_type,
            device,
        } => {
            out.extend_from_slice(&[AD_JID, *domain_type, *device]);
            write_string(user, out)?;
        }
        Jid::Messenger { user, device } => {
            out.push(FB_JID);
            write_string(user, out)?;
            out.extend_from_slice(&device.to_be_bytes());
            write_string("msgr", out)?;
        }
        Jid::Interop {
            user,
            device,
            integrator,
        } => {
            out.push(INTEROP_JID);
            write_string(user, out)?;
            out.extend_from_slice(&device.to_be_bytes());
            out.extend_from_slice(&integrator.to_be_bytes());
            write_string("interop", out)?;
        }
    }
    Ok(())
}
