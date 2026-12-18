//! Subconjunto de `waE2E.Message` e `waCommon.MessageKey` usado pelo Ferrux.
//! Números de campo conferidos em whatsmeow `proto/waE2E/WAWebProtobufsE2E.proto`.

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct MessageProto {
    #[prost(string, optional, tag = "1")]
    pub conversation: Option<String>,
    #[prost(message, optional, tag = "2")]
    pub sender_key_distribution: Option<SenderKeyDistributionProto>,
    #[prost(message, optional, tag = "4")]
    pub contact: Option<ContactProto>,
    #[prost(message, optional, tag = "5")]
    pub location: Option<LocationProto>,
    #[prost(message, optional, tag = "6")]
    pub extended_text: Option<ExtendedTextProto>,
    #[prost(message, optional, boxed, tag = "12")]
    pub protocol: Option<Box<ProtocolProto>>,
    #[prost(message, optional, tag = "18")]
    pub live_location: Option<LiveLocationProto>,
    #[prost(message, optional, boxed, tag = "37")]
    pub view_once: Option<Box<FutureProofProto>>,
    #[prost(message, optional, boxed, tag = "40")]
    pub ephemeral: Option<Box<FutureProofProto>>,
    #[prost(message, optional, tag = "46")]
    pub reaction: Option<ReactionProto>,
    #[prost(message, optional, boxed, tag = "55")]
    pub view_once_v2: Option<Box<FutureProofProto>>,
    #[prost(message, optional, boxed, tag = "58")]
    pub edited: Option<Box<FutureProofProto>>,
}

/// Distribuição da Sender Key de um grupo (`SenderKeyDistributionMessage`).
#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct SenderKeyDistributionProto {
    #[prost(string, optional, tag = "1")]
    pub group_id: Option<String>,
    #[prost(bytes = "vec", optional, tag = "2")]
    pub axolotl: Option<Vec<u8>>,
}

/// Embrulho genérico (`FutureProofMessage`).
#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct FutureProofProto {
    #[prost(message, optional, tag = "1")]
    pub message: Option<MessageProto>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct ExtendedTextProto {
    #[prost(string, optional, tag = "1")]
    pub text: Option<String>,
    #[prost(message, optional, tag = "17")]
    pub context: Option<ContextInfoProto>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct ContextInfoProto {
    #[prost(string, optional, tag = "1")]
    pub stanza_id: Option<String>,
    #[prost(string, optional, tag = "2")]
    pub participant: Option<String>,
    #[prost(message, optional, boxed, tag = "3")]
    pub quoted_message: Option<Box<MessageProto>>,
    #[prost(string, repeated, tag = "15")]
    pub mentioned_jid: Vec<String>,
    #[prost(uint32, optional, tag = "21")]
    pub forwarding_score: Option<u32>,
    #[prost(bool, optional, tag = "22")]
    pub is_forwarded: Option<bool>,
    #[prost(uint32, optional, tag = "25")]
    pub expiration: Option<u32>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct MessageKeyProto {
    #[prost(string, optional, tag = "1")]
    pub remote_jid: Option<String>,
    #[prost(bool, optional, tag = "2")]
    pub from_me: Option<bool>,
    #[prost(string, optional, tag = "3")]
    pub id: Option<String>,
    #[prost(string, optional, tag = "4")]
    pub participant: Option<String>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct ReactionProto {
    #[prost(message, optional, tag = "1")]
    pub key: Option<MessageKeyProto>,
    #[prost(string, optional, tag = "2")]
    pub text: Option<String>,
    #[prost(int64, optional, tag = "4")]
    pub sender_timestamp_ms: Option<i64>,
}

/// `ProtocolMessage.Type`: `REVOKE` = 0, `HISTORY_SYNC_NOTIFICATION` = 5,
/// `MESSAGE_EDIT` = 14.
pub(super) const PROTOCOL_REVOKE: i32 = 0;
pub(super) const PROTOCOL_HISTORY_SYNC_NOTIFICATION: i32 = 5;
pub(super) const PROTOCOL_MESSAGE_EDIT: i32 = 14;
/// `PEER_DATA_OPERATION_REQUEST_MESSAGE` = 16 e `..._RESPONSE_MESSAGE` = 17.
pub(super) const PROTOCOL_PEER_REQUEST: i32 = 16;
pub(super) const PROTOCOL_PEER_RESPONSE: i32 = 17;
/// `PeerDataOperationRequestType.PLACEHOLDER_MESSAGE_RESEND`.
pub(super) const PEER_PLACEHOLDER_RESEND: i32 = 4;

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct ProtocolProto {
    #[prost(message, optional, tag = "1")]
    pub key: Option<MessageKeyProto>,
    #[prost(int32, optional, tag = "2")]
    pub kind: Option<i32>,
    #[prost(message, optional, tag = "6")]
    pub history_sync_notification: Option<HistorySyncNotificationProto>,
    #[prost(message, optional, tag = "14")]
    pub edited_message: Option<MessageProto>,
    #[prost(int64, optional, tag = "15")]
    pub timestamp_ms: Option<i64>,
    #[prost(message, optional, tag = "16")]
    pub peer_request: Option<PeerRequestProto>,
    #[prost(message, optional, tag = "17")]
    pub peer_response: Option<PeerResponseProto>,
}

/// `PeerDataOperationRequestMessage` (só o reenvio de mensagem indisponível).
#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct PeerRequestProto {
    #[prost(int32, optional, tag = "1")]
    pub kind: Option<i32>,
    #[prost(message, repeated, tag = "5")]
    pub placeholder_resend: Vec<PlaceholderResendRequestProto>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct PlaceholderResendRequestProto {
    #[prost(message, optional, tag = "1")]
    pub key: Option<MessageKeyProto>,
}

/// `PeerDataOperationRequestResponseMessage`.
#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct PeerResponseProto {
    #[prost(int32, optional, tag = "1")]
    pub kind: Option<i32>,
    #[prost(string, optional, tag = "2")]
    pub stanza_id: Option<String>,
    #[prost(message, repeated, tag = "3")]
    pub results: Vec<PeerResultProto>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct PeerResultProto {
    #[prost(message, optional, tag = "4")]
    pub placeholder_resend: Option<PlaceholderResendResponseProto>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct PlaceholderResendResponseProto {
    /// `WebMessageInfo` serializado.
    #[prost(bytes = "vec", optional, tag = "1")]
    pub web_message_info: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct HistorySyncNotificationProto {
    #[prost(bytes = "vec", optional, tag = "1")]
    pub file_sha256: Option<Vec<u8>>,
    #[prost(uint64, optional, tag = "2")]
    pub file_length: Option<u64>,
    #[prost(bytes = "vec", optional, tag = "3")]
    pub media_key: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "4")]
    pub file_enc_sha256: Option<Vec<u8>>,
    #[prost(string, optional, tag = "5")]
    pub direct_path: Option<String>,
    #[prost(int32, optional, tag = "6")]
    pub sync_type: Option<i32>,
    #[prost(uint32, optional, tag = "7")]
    pub chunk_order: Option<u32>,
    #[prost(uint32, optional, tag = "9")]
    pub progress: Option<u32>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct ContactProto {
    #[prost(string, optional, tag = "1")]
    pub display_name: Option<String>,
    #[prost(string, optional, tag = "16")]
    pub vcard: Option<String>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct LocationProto {
    #[prost(double, optional, tag = "1")]
    pub latitude: Option<f64>,
    #[prost(double, optional, tag = "2")]
    pub longitude: Option<f64>,
    #[prost(string, optional, tag = "3")]
    pub name: Option<String>,
    #[prost(string, optional, tag = "4")]
    pub address: Option<String>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct LiveLocationProto {
    #[prost(double, optional, tag = "1")]
    pub latitude: Option<f64>,
    #[prost(double, optional, tag = "2")]
    pub longitude: Option<f64>,
    #[prost(string, optional, tag = "6")]
    pub caption: Option<String>,
    #[prost(int64, optional, tag = "7")]
    pub sequence_number: Option<i64>,
}

/// `Message` com só a `deviceSentMessage` (campo 31). A interna fica em bytes.
#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct DeviceSentEnvelope {
    #[prost(message, optional, tag = "31")]
    pub device_sent: Option<DeviceSentProto>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct DeviceSentProto {
    #[prost(string, optional, tag = "1")]
    pub destination_jid: Option<String>,
    #[prost(bytes = "vec", optional, tag = "2")]
    pub message: Option<Vec<u8>>,
}
