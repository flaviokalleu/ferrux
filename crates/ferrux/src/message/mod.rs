//! Mensagens 1:1: conteúdo (`waE2E.Message`), padding, nós `enc` e pacotes
//! de prekeys da resposta do servidor. Formatos conferidos em whatsmeow
//! `send.go`, `message.go` e `prekeys.go`.

mod content;
pub(crate) use content::{decode_key, encode_key};
mod enc;
mod padding;
mod prekeys;
mod proto;
mod receipt;
mod stanza;
mod usync;

pub use content::{
    Coordinates, HistoryNotification, MessageContent, MessageKey, Quote, TextContext,
    parse_sender_key_distribution, sender_key_distribution_message, unwrap_device_sent,
    wrap_device_sent,
};
pub use enc::{EncKind, EncPayload, enc_node, parse_enc};
pub use padding::{PaddingError, pad, unpad};
pub use prekeys::{PreKeyError, parse_prekey_bundle, parse_prekey_response, prekey_query};
pub use receipt::{
    DeliveryStatus, Receipt, ReceiptKind, RetryKeys, ack_for, parse_receipt, read_receipt,
    receipt_for, retry_receipt,
};
pub use stanza::{
    IncomingMessage, MESSAGE_ID_PREFIX, group_message_stanza, message_id, message_stanza,
    parse_incoming, participant_hash,
};
pub use usync::{
    UserInfo, device_query, parse_device_list, parse_device_response, parse_user_info,
    user_info_query,
};
