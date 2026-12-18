//! History Sync: bloco baixado e decifrado (`MediaKind::History`), comprimido
//! com zlib, com o Protobuf `waHistorySync.HistorySync` (whatsmeow
//! `message.go` `handleHistorySyncNotification`).

use miniz_oxide::inflate::decompress_to_vec_zlib_with_limit;
use prost::Message as _;

use crate::message::{MessageContent, MessageKey, decode_key, encode_key};

const MAX_CONVERSATIONS: usize = 100_000;

#[derive(Clone, PartialEq, prost::Message)]
struct HistorySyncProto {
    #[prost(int32, optional, tag = "1")]
    sync_type: Option<i32>,
    #[prost(message, repeated, tag = "2")]
    conversations: Vec<ConversationProto>,
    #[prost(uint32, optional, tag = "5")]
    chunk_order: Option<u32>,
    #[prost(uint32, optional, tag = "6")]
    progress: Option<u32>,
    #[prost(message, repeated, tag = "7")]
    pushnames: Vec<PushnameProto>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct ConversationProto {
    #[prost(string, optional, tag = "1")]
    id: Option<String>,
    #[prost(message, repeated, tag = "2")]
    messages: Vec<HistorySyncMsgProto>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct HistorySyncMsgProto {
    #[prost(message, optional, tag = "1")]
    message: Option<WebMessageInfoProto>,
}

/// `WebMessageInfo` com a chave e a mensagem mantidas em bytes, lidas pelo
/// módulo `message`.
#[derive(Clone, PartialEq, prost::Message)]
struct WebMessageInfoProto {
    #[prost(bytes = "vec", optional, tag = "1")]
    key: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "2")]
    message: Option<Vec<u8>>,
    #[prost(uint64, optional, tag = "3")]
    timestamp: Option<u64>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct PushnameProto {
    #[prost(string, optional, tag = "1")]
    id: Option<String>,
    #[prost(string, optional, tag = "2")]
    pushname: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HistoryError {
    /// zlib inválido ou acima do limite.
    Decompression,
    Malformed,
    TooManyConversations,
}

impl std::fmt::Display for HistoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Decompression => "histórico com zlib inválido ou grande demais",
            Self::Malformed => "histórico malformado",
            Self::TooManyConversations => "histórico com conversas demais",
        })
    }
}

impl std::error::Error for HistoryError {}

/// Mensagem do histórico.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryMessage {
    pub key: MessageKey,
    pub timestamp: u64,
    pub content: MessageContent,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Conversation {
    pub id: String,
    pub messages: Vec<HistoryMessage>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HistorySync {
    /// `HistorySyncType` (0 bootstrap inicial, 2 completo, 3 recente, 4 nomes...).
    pub sync_type: i32,
    pub chunk_order: u32,
    pub progress: u32,
    pub conversations: Vec<Conversation>,
    /// `(JID, nome de exibição)`.
    pub pushnames: Vec<(String, String)>,
}

fn web_message(info: WebMessageInfoProto) -> Option<HistoryMessage> {
    Some(HistoryMessage {
        key: decode_key(&info.key?)?,
        timestamp: info.timestamp.unwrap_or(0),
        content: MessageContent::decode(&info.message.unwrap_or_default())?,
    })
}

pub(crate) fn encode_web_message(message: &HistoryMessage) -> Vec<u8> {
    WebMessageInfoProto {
        key: Some(encode_key(&message.key)),
        message: Some(message.content.encode()),
        timestamp: Some(message.timestamp),
    }
    .encode_to_vec()
}

/// Um `WebMessageInfo` serializado; `None` sem chave ou com conteúdo ilegível.
pub(crate) fn decode_web_message(bytes: &[u8]) -> Option<HistoryMessage> {
    web_message(WebMessageInfoProto::decode(bytes).ok()?)
}

/// Descomprime (até `max_len` bytes) e lê um bloco de histórico decifrado.
/// Mensagens sem chave ou com conteúdo ilegível são omitidas.
pub fn decode_history(compressed: &[u8], max_len: usize) -> Result<HistorySync, HistoryError> {
    let raw = decompress_to_vec_zlib_with_limit(compressed, max_len)
        .map_err(|_| HistoryError::Decompression)?;
    let proto = HistorySyncProto::decode(raw.as_slice()).map_err(|_| HistoryError::Malformed)?;
    if proto.conversations.len() > MAX_CONVERSATIONS {
        return Err(HistoryError::TooManyConversations);
    }
    let conversations = proto
        .conversations
        .into_iter()
        .filter_map(|c| {
            let messages = c
                .messages
                .into_iter()
                .filter_map(|m| web_message(m.message?))
                .collect();
            Some(Conversation {
                id: c.id?,
                messages,
            })
        })
        .collect();
    Ok(HistorySync {
        sync_type: proto.sync_type.unwrap_or(0),
        chunk_order: proto.chunk_order.unwrap_or(0),
        progress: proto.progress.unwrap_or(0),
        conversations,
        pushnames: proto
            .pushnames
            .into_iter()
            .filter_map(|p| Some((p.id?, p.pushname?)))
            .collect(),
    })
}
