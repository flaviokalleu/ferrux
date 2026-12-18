//! Mensagens 1:1: conteúdo (`waE2E.Message`), padding, nós `enc` e pacotes
//! de prekeys da resposta do servidor. Formatos conferidos em whatsmeow
//! `send.go`, `message.go` e `prekeys.go`.

mod content;
pub(crate) use content::decode_key;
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
pub use prekeys::{PreKeyError, parse_prekey_bundle};
pub use receipt::{
    DeliveryStatus, Receipt, ReceiptKind, ack_for, parse_receipt, read_receipt, receipt_for,
};
pub use stanza::{
    IncomingMessage, MESSAGE_ID_PREFIX, group_message_stanza, message_id, message_stanza,
    parse_incoming, participant_hash,
};
pub use usync::{device_query, parse_device_list, parse_device_response};
