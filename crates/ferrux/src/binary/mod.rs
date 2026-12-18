//! Nó binário do WhatsApp (formato WAP, dicionário versão 3).
//!
//! Formato confirmado em whatsmeow `binary/decoder.go`, oxidezap
//! `wacore/binary/src/decoder.rs` e Zapo `src/transport/binary/decoder.ts`;
//! ver `docs/auditoria.md`. Esta camada recebe o corpo de um quadro já
//! decifrado; [`unpack`] retira o byte de formato e descomprime.

mod decoder;
mod encoder;
mod tokens;
mod unpack;

use std::fmt;

pub use decoder::decode_node;
pub use encoder::{EncodeError, encode_node};
pub use tokens::DICT_VERSION;
pub use unpack::{MAX_UNPACKED_LEN, unpack};

/// Profundidade máxima de nós aninhados. Limite local: o protocolo não define um,
/// e sem ele um quadro malicioso esgotaria a pilha.
pub const MAX_NODE_DEPTH: usize = 64;

/// Nó decodificado: `tag`, atributos em ordem de chegada e conteúdo.
#[derive(Clone, PartialEq, Eq)]
pub struct Node {
    pub tag: String,
    pub attrs: Vec<(String, AttrValue)>,
    pub content: Content,
}

impl Node {
    /// Valor do primeiro atributo com essa chave.
    pub fn attr(&self, key: &str) -> Option<&AttrValue> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
}

/// Valor de atributo: texto ou JID codificado de forma compacta.
#[derive(Clone, PartialEq, Eq)]
pub enum AttrValue {
    Text(String),
    Jid(Jid),
}

/// Conteúdo de um nó.
#[derive(Clone, PartialEq, Eq)]
pub enum Content {
    None,
    Nodes(Vec<Node>),
    Bytes(Vec<u8>),
    Text(String),
    Jid(Jid),
}

/// Endereço do WhatsApp nas quatro codificações do formato binário.
#[derive(Clone, PartialEq, Eq)]
pub enum Jid {
    /// `JID_PAIR`: `user@server`, ou só `server` quando o usuário vem vazio.
    Pair {
        user: Option<String>,
        server: String,
    },
    /// `AD_JID`: dispositivo de um usuário; `domain_type` escolhe o servidor.
    Device {
        user: String,
        domain_type: u8,
        device: u8,
    },
    /// `FB_JID`: servidor `msgr`.
    Messenger { user: String, device: u16 },
    /// `INTEROP_JID`: servidor `interop`.
    Interop {
        user: String,
        device: u16,
        integrator: u16,
    },
}

impl Jid {
    /// Servidor implícito de um `AD_JID` (Zapo `decodeJidU`, whatsmeow `NewADJID`).
    fn device_server(domain_type: u8) -> &'static str {
        match domain_type {
            0x01 => "lid",
            0x81 => "hosted.lid",
            d if d & 0x80 != 0 && d & 0x01 == 0 => "hosted",
            _ => "s.whatsapp.net",
        }
    }
}

// A forma textual é a dos clientes de referência; é dado pessoal, por isso não
// aparece em `Debug`.
impl fmt::Display for Jid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pair { user: None, server } => f.write_str(server),
            Self::Pair {
                user: Some(user),
                server,
            } => write!(f, "{user}@{server}"),
            Self::Device {
                user,
                domain_type,
                device,
            } => {
                let server = Self::device_server(*domain_type);
                if *device == 0 {
                    write!(f, "{user}@{server}")
                } else {
                    write!(f, "{user}:{device}@{server}")
                }
            }
            Self::Messenger { user, device } => write!(f, "{user}:{device}@msgr"),
            Self::Interop {
                user,
                device,
                integrator,
            } => {
                write!(f, "{integrator}-{user}:{device}@interop")
            }
        }
    }
}

impl fmt::Debug for Jid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            Self::Pair { .. } => "Pair",
            Self::Device { .. } => "Device",
            Self::Messenger { .. } => "Messenger",
            Self::Interop { .. } => "Interop",
        };
        write!(f, "Jid::{kind}(..)")
    }
}

impl fmt::Debug for AttrValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => write!(f, "Text(len={})", text.len()),
            Self::Jid(jid) => jid.fmt(f),
        }
    }
}

impl fmt::Debug for Content {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => f.write_str("None"),
            Self::Nodes(nodes) => f.debug_list().entries(nodes).finish(),
            Self::Bytes(bytes) => write!(f, "Bytes(len={})", bytes.len()),
            Self::Text(text) => write!(f, "Text(len={})", text.len()),
            Self::Jid(jid) => jid.fmt(f),
        }
    }
}

// Mostra estrutura (tag, chaves) e esconde valores, que podem ser privados.
impl fmt::Debug for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Node")
            .field("tag", &self.tag)
            .field("attrs", &self.attrs)
            .field("content", &self.content)
            .finish()
    }
}

/// Falhas ao decodificar um nó binário.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BinaryError {
    /// A entrada terminou antes do fim do nó.
    UnexpectedEnd { offset: usize },
    /// Byte de token sem significado nessa posição.
    InvalidToken { token: u8, offset: usize },
    /// Nó com lista vazia, sem tag ou com tag que não é texto.
    InvalidNode { offset: usize },
    /// Chave de atributo que não é texto.
    InvalidAttrKey { offset: usize },
    /// JID com servidor ausente ou incompatível com o tipo.
    InvalidJid { offset: usize },
    /// Nibble ou hexadecimal compactado inválido.
    InvalidPacked { offset: usize },
    /// Texto que não é UTF-8 válido.
    InvalidUtf8 { offset: usize },
    /// Aninhamento acima de [`MAX_NODE_DEPTH`].
    TooDeep { offset: usize },
    /// Bytes sobrando depois do nó.
    TrailingBytes { remaining: usize },
    /// Corpo sem o byte de formato.
    EmptyPayload,
    /// Fluxo zlib inválido ou truncado.
    InvalidCompression,
    /// O nó descomprimido passaria do limite local.
    UnpackedTooLarge { limit: usize },
}

impl fmt::Display for BinaryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEnd { offset } => write!(f, "nó truncado na posição {offset}"),
            Self::InvalidToken { token, offset } => {
                write!(f, "token {token} inválido na posição {offset}")
            }
            Self::InvalidNode { offset } => write!(f, "nó inválido na posição {offset}"),
            Self::InvalidAttrKey { offset } => {
                write!(f, "chave de atributo inválida na posição {offset}")
            }
            Self::InvalidJid { offset } => write!(f, "JID inválido na posição {offset}"),
            Self::InvalidPacked { offset } => {
                write!(f, "texto compactado inválido na posição {offset}")
            }
            Self::InvalidUtf8 { offset } => write!(f, "texto não UTF-8 na posição {offset}"),
            Self::TooDeep { offset } => write!(
                f,
                "aninhamento acima de {MAX_NODE_DEPTH} níveis na posição {offset}"
            ),
            Self::TrailingBytes { remaining } => {
                write!(f, "{remaining} bytes sobrando depois do nó")
            }
            Self::EmptyPayload => f.write_str("corpo do quadro vazio, sem byte de formato"),
            Self::InvalidCompression => f.write_str("compressão zlib inválida"),
            Self::UnpackedTooLarge { limit } => {
                write!(f, "nó descomprimido acima do limite de {limit} bytes")
            }
        }
    }
}

impl std::error::Error for BinaryError {}
