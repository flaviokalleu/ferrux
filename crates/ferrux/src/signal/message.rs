//! Formatos das mensagens: byte de versão seguido de Protobuf
//! (`WhisperTextProtocol.proto` da libsignal; números de campo conferidos em
//! go.mau.fi/libsignal `serialize/WhisperTextProtocol.pb.go`).

use prost::Message;

use super::{SIGNAL_VERSION, SignalError, parse_public, serialize_public};

/// Tamanho do MAC truncado no fim de uma [`SignalMessage`].
pub(super) const MAC_LEN: usize = 8;
/// Tamanho da assinatura no fim de uma mensagem de Sender Key.
pub(super) const SIGNATURE_LEN: usize = 64;
const VERSION_BYTE: u8 = (SIGNAL_VERSION << 4) | SIGNAL_VERSION;

#[derive(Clone, PartialEq, Message)]
struct SignalMessageProto {
    #[prost(bytes = "vec", optional, tag = "1")]
    ratchet_key: Option<Vec<u8>>,
    #[prost(uint32, optional, tag = "2")]
    counter: Option<u32>,
    #[prost(uint32, optional, tag = "3")]
    previous_counter: Option<u32>,
    #[prost(bytes = "vec", optional, tag = "4")]
    ciphertext: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
struct PreKeySignalMessageProto {
    #[prost(uint32, optional, tag = "1")]
    pre_key_id: Option<u32>,
    #[prost(bytes = "vec", optional, tag = "2")]
    base_key: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "3")]
    identity_key: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "4")]
    message: Option<Vec<u8>>,
    #[prost(uint32, optional, tag = "5")]
    registration_id: Option<u32>,
    #[prost(uint32, optional, tag = "6")]
    signed_pre_key_id: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(super) struct SenderKeyMessageProto {
    #[prost(uint32, optional, tag = "1")]
    pub id: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    pub iteration: Option<u32>,
    #[prost(bytes = "vec", optional, tag = "3")]
    pub ciphertext: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
pub(super) struct SenderKeyDistributionProto {
    #[prost(uint32, optional, tag = "1")]
    pub id: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    pub iteration: Option<u32>,
    #[prost(bytes = "vec", optional, tag = "3")]
    pub chain_key: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "4")]
    pub signing_key: Option<Vec<u8>>,
}

/// Separa e confere o byte de versão. Versões antigas ou futuras são recusadas.
pub(super) fn split_version(bytes: &[u8]) -> Result<&[u8], SignalError> {
    let (&first, rest) = bytes.split_first().ok_or(SignalError::Malformed)?;
    if first >> 4 != SIGNAL_VERSION {
        return Err(SignalError::UnsupportedVersion {
            version: first >> 4,
        });
    }
    Ok(rest)
}

pub(super) fn with_version(proto: &impl Message) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + proto.encoded_len());
    out.push(VERSION_BYTE);
    proto
        .encode(&mut out)
        .expect("Vec cresce conforme necessário");
    out
}

/// Mensagem do Double Ratchet (`msg` no nó `enc`). O MAC é conferido pela sessão.
#[derive(Clone, PartialEq, Eq)]
pub struct SignalMessage {
    pub ratchet_key: [u8; 32],
    pub counter: u32,
    pub previous_counter: u32,
    pub ciphertext: Vec<u8>,
    /// Bytes cobertos pelo MAC: versão + Protobuf.
    pub(super) mac_input: Vec<u8>,
    pub(super) mac: [u8; MAC_LEN],
}

impl SignalMessage {
    pub fn parse(bytes: &[u8]) -> Result<Self, SignalError> {
        if bytes.len() < 1 + MAC_LEN {
            return Err(SignalError::Malformed);
        }
        let (mac_input, mac) = bytes.split_at(bytes.len() - MAC_LEN);
        let proto = SignalMessageProto::decode(split_version(mac_input)?)
            .map_err(|_| SignalError::Malformed)?;
        let (Some(ratchet_key), Some(counter), Some(ciphertext)) =
            (proto.ratchet_key, proto.counter, proto.ciphertext)
        else {
            return Err(SignalError::Malformed);
        };
        Ok(Self {
            ratchet_key: parse_public(&ratchet_key)?,
            counter,
            previous_counter: proto.previous_counter.unwrap_or(0),
            ciphertext,
            mac_input: mac_input.to_vec(),
            mac: mac.try_into().map_err(|_| SignalError::Malformed)?,
        })
    }

    /// Bytes da mensagem sem o MAC, que é calculado pela sessão.
    pub(super) fn encode_unsigned(
        ratchet_key: &[u8; 32],
        counter: u32,
        previous_counter: u32,
        ciphertext: Vec<u8>,
    ) -> Vec<u8> {
        with_version(&SignalMessageProto {
            ratchet_key: Some(serialize_public(ratchet_key).to_vec()),
            counter: Some(counter),
            previous_counter: Some(previous_counter),
            ciphertext: Some(ciphertext),
        })
    }
}

/// Primeira mensagem de uma sessão (`pkmsg`): X3DH + a primeira [`SignalMessage`].
#[derive(Clone, PartialEq, Eq)]
pub struct PreKeySignalMessage {
    pub registration_id: u32,
    pub pre_key_id: Option<u32>,
    pub signed_pre_key_id: u32,
    pub base_key: [u8; 32],
    pub identity_key: [u8; 32],
    pub message: SignalMessage,
}

impl PreKeySignalMessage {
    pub fn parse(bytes: &[u8]) -> Result<Self, SignalError> {
        let proto = PreKeySignalMessageProto::decode(split_version(bytes)?)
            .map_err(|_| SignalError::Malformed)?;
        let (Some(signed_pre_key_id), Some(base_key), Some(identity_key), Some(message)) = (
            proto.signed_pre_key_id,
            proto.base_key,
            proto.identity_key,
            proto.message,
        ) else {
            return Err(SignalError::Malformed);
        };
        Ok(Self {
            registration_id: proto.registration_id.unwrap_or(0),
            pre_key_id: proto.pre_key_id,
            signed_pre_key_id,
            base_key: parse_public(&base_key)?,
            identity_key: parse_public(&identity_key)?,
            message: SignalMessage::parse(&message)?,
        })
    }

    pub(super) fn encode(
        registration_id: u32,
        pre_key_id: Option<u32>,
        signed_pre_key_id: u32,
        base_key: &[u8; 32],
        identity_key: &[u8; 32],
        message: Vec<u8>,
    ) -> Vec<u8> {
        with_version(&PreKeySignalMessageProto {
            pre_key_id,
            base_key: Some(serialize_public(base_key).to_vec()),
            identity_key: Some(serialize_public(identity_key).to_vec()),
            message: Some(message),
            registration_id: Some(registration_id),
            signed_pre_key_id: Some(signed_pre_key_id),
        })
    }
}

impl std::fmt::Debug for SignalMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignalMessage")
            .field("counter", &self.counter)
            .field("ciphertext_len", &self.ciphertext.len())
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for PreKeySignalMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreKeySignalMessage")
            .field("pre_key_id", &self.pre_key_id)
            .field("signed_pre_key_id", &self.signed_pre_key_id)
            .field("message", &self.message)
            .finish_non_exhaustive()
    }
}
