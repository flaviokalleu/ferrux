//! Pareamento por QR (whatsmeow `pair.go`): códigos a partir de `pair-device`
//! e verificação do `pair-success` (HMAC com o segredo ADV, assinatura da
//! conta e assinatura do dispositivo).

use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use prost::Message;
use sha2::Sha256;

use crate::{AttrValue, Content, Jid, KeyPair, Node};

/// Começo do link codificado no QR.
pub const QR_LINK_PREFIX: &str = "https://wa.me/settings/linked_devices#";
/// Tipo de cliente "outro cliente web" (whatsmeow `PairClientOtherWebClient`).
pub const PAIR_CLIENT_OTHER_WEB: &str = "9";

const ACCOUNT_SIGNATURE_PREFIX: [u8; 2] = [6, 0];
const DEVICE_SIGNATURE_PREFIX: [u8; 2] = [6, 1];
const HOSTED_ACCOUNT_SIGNATURE_PREFIX: [u8; 2] = [6, 5];
const ENCRYPTION_TYPE_HOSTED: i32 = 1;
const SERVER: &str = "s.whatsapp.net";

#[derive(Clone, PartialEq, Message)]
struct SignedDeviceIdentityHmac {
    #[prost(bytes = "vec", optional, tag = "1")]
    details: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "2")]
    hmac: Option<Vec<u8>>,
    #[prost(int32, optional, tag = "3")]
    account_type: Option<i32>,
}

#[derive(Clone, PartialEq, Message)]
struct SignedDeviceIdentity {
    #[prost(bytes = "vec", optional, tag = "1")]
    details: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "2")]
    account_signature_key: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "3")]
    account_signature: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "4")]
    device_signature: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
struct DeviceIdentity {
    #[prost(uint32, optional, tag = "1")]
    raw_id: Option<u32>,
    #[prost(uint64, optional, tag = "2")]
    timestamp: Option<u64>,
    #[prost(uint32, optional, tag = "3")]
    key_index: Option<u32>,
    #[prost(int32, optional, tag = "4")]
    account_type: Option<i32>,
    #[prost(int32, optional, tag = "5")]
    device_type: Option<i32>,
}

/// Texto do QR: link + ref, chave Noise, identidade, segredo ADV e tipo de cliente.
pub fn qr_code(
    reference: &str,
    noise_public: &[u8; 32],
    identity_public: &[u8; 32],
    adv_secret: &[u8; 32],
    client_type: &str,
) -> String {
    format!(
        "{QR_LINK_PREFIX}{reference},{},{},{},{client_type}",
        STANDARD.encode(noise_public),
        STANDARD.encode(identity_public),
        STANDARD.encode(adv_secret),
    )
}

/// Falhas do pareamento, com o código que o cliente devolve ao servidor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PairError {
    /// Protobuf do `device-identity` inválido.
    Malformed,
    /// HMAC com o segredo ADV não confere: o QR não foi lido por este cliente.
    HmacMismatch,
    /// A assinatura da conta sobre esta identidade não confere.
    SignatureMismatch,
}

impl PairError {
    /// Código e texto do `iq type="error"` (whatsmeow `sendPairError`).
    pub fn reply(self) -> (u16, &'static str) {
        match self {
            Self::Malformed => (500, "internal-error"),
            Self::HmacMismatch => (401, "hmac-mismatch"),
            Self::SignatureMismatch => (401, "signature-mismatch"),
        }
    }
}

impl fmt::Display for PairError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Malformed => "identidade do dispositivo malformada",
            Self::HmacMismatch => "HMAC do pareamento não confere",
            Self::SignatureMismatch => "assinatura da conta não confere",
        })
    }
}

impl std::error::Error for PairError {}

/// Resultado de um `pair-success` válido.
#[derive(Clone, PartialEq, Eq)]
pub struct PairSuccess {
    /// `ADVSignedDeviceIdentity` com a assinatura do dispositivo, para guardar.
    pub account: Vec<u8>,
    /// Mesma identidade sem a chave da conta, enviada em `pair-device-sign`.
    pub self_signed_device_identity: Vec<u8>,
    pub key_index: u32,
    /// Identidade do aparelho principal (`accountSignatureKey`).
    pub main_device_identity: [u8; 32],
}

impl fmt::Debug for PairSuccess {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairSuccess")
            .field("key_index", &self.key_index)
            .finish_non_exhaustive()
    }
}

/// Verifica o conteúdo de `device-identity` e assina como dispositivo.
/// `random` são 64 bytes novos para a assinatura XEdDSA.
pub fn verify_pair_success(
    device_identity: &[u8],
    adv_secret: &[u8; 32],
    identity: &KeyPair,
    random: &[u8; 64],
) -> Result<PairSuccess, PairError> {
    let container =
        SignedDeviceIdentityHmac::decode(device_identity).map_err(|_| PairError::Malformed)?;
    let (Some(details), Some(tag)) = (container.details, container.hmac) else {
        return Err(PairError::Malformed);
    };
    let mut mac =
        <Hmac<Sha256> as KeyInit>::new_from_slice(adv_secret).expect("HMAC aceita qualquer chave");
    if container.account_type == Some(ENCRYPTION_TYPE_HOSTED) {
        mac.update(&HOSTED_ACCOUNT_SIGNATURE_PREFIX);
    }
    mac.update(&details);
    mac.verify_slice(&tag)
        .map_err(|_| PairError::HmacMismatch)?;

    let mut signed =
        SignedDeviceIdentity::decode(details.as_slice()).map_err(|_| PairError::Malformed)?;
    let identity_details = signed.details.clone().ok_or(PairError::Malformed)?;
    let parsed =
        DeviceIdentity::decode(identity_details.as_slice()).map_err(|_| PairError::Malformed)?;
    let account_key: [u8; 32] = signed
        .account_signature_key
        .as_deref()
        .and_then(|k| k.try_into().ok())
        .ok_or(PairError::SignatureMismatch)?;
    let account_signature: [u8; 64] = signed
        .account_signature
        .as_deref()
        .and_then(|s| s.try_into().ok())
        .ok_or(PairError::SignatureMismatch)?;
    let prefix = if parsed.device_type == Some(ENCRYPTION_TYPE_HOSTED) {
        HOSTED_ACCOUNT_SIGNATURE_PREFIX
    } else {
        ACCOUNT_SIGNATURE_PREFIX
    };
    let message = [&prefix[..], &identity_details, identity.public()].concat();
    if !crate::xeddsa::verify(&account_key, &message, &account_signature) {
        return Err(PairError::SignatureMismatch);
    }

    let to_sign = [
        &DEVICE_SIGNATURE_PREFIX[..],
        &identity_details,
        identity.public(),
        &account_key,
    ]
    .concat();
    signed.device_signature = Some(identity.sign(&to_sign, random).to_vec());
    let account = signed.encode_to_vec();
    signed.account_signature_key = None;
    Ok(PairSuccess {
        account,
        self_signed_device_identity: signed.encode_to_vec(),
        key_index: parsed.key_index.unwrap_or(0),
        main_device_identity: account_key,
    })
}

fn server_jid() -> AttrValue {
    AttrValue::Jid(Jid::Pair {
        user: None,
        server: SERVER.to_owned(),
    })
}

fn iq(id: &str, kind: &str, content: Content) -> Node {
    Node {
        tag: "iq".to_owned(),
        attrs: vec![
            ("to".to_owned(), server_jid()),
            ("type".to_owned(), AttrValue::Text(kind.to_owned())),
            ("id".to_owned(), AttrValue::Text(id.to_owned())),
        ],
        content,
    }
}

/// Refs do `pair-device` (uma por QR, renovado a cada expiração).
pub fn pair_device_refs(pair_device: &Node) -> Vec<String> {
    let Content::Nodes(children) = &pair_device.content else {
        return Vec::new();
    };
    children
        .iter()
        .filter(|c| c.tag == "ref")
        .filter_map(|c| match &c.content {
            Content::Bytes(b) => String::from_utf8(b.clone()).ok(),
            Content::Text(t) => Some(t.clone()),
            _ => None,
        })
        .collect()
}

/// JIDs da conta no `pair-success`: `<device jid lid>` (whatsmeow
/// `handlePairSuccess`). Guarde com `Device::set_own_jid`.
pub fn pair_success_jids(pair_success: &Node) -> Option<(Jid, Option<Jid>)> {
    let Content::Nodes(children) = &pair_success.content else {
        return None;
    };
    let device = children.iter().find(|c| c.tag == "device")?;
    let Some(AttrValue::Jid(jid)) = device.attr("jid") else {
        return None;
    };
    let lid = match device.attr("lid") {
        Some(AttrValue::Jid(lid)) => Some(lid.clone()),
        _ => None,
    };
    Some((jid.clone(), lid))
}

/// Confirmação do `iq` que trouxe o `pair-device`.
pub fn pair_device_ack(iq_id: &str) -> Node {
    iq(iq_id, "result", Content::None)
}

/// Resposta ao `pair-success` válido.
pub fn pair_device_sign(iq_id: &str, success: &PairSuccess) -> Node {
    let identity = Node {
        tag: "device-identity".to_owned(),
        attrs: vec![(
            "key-index".to_owned(),
            AttrValue::Text(success.key_index.to_string()),
        )],
        content: Content::Bytes(success.self_signed_device_identity.clone()),
    };
    let sign = Node {
        tag: "pair-device-sign".to_owned(),
        attrs: Vec::new(),
        content: Content::Nodes(vec![identity]),
    };
    iq(iq_id, "result", Content::Nodes(vec![sign]))
}

/// Resposta a um `pair-success` recusado.
pub fn pair_error(iq_id: &str, error: PairError) -> Node {
    let (code, text) = error.reply();
    let node = Node {
        tag: "error".to_owned(),
        attrs: vec![
            ("code".to_owned(), AttrValue::Text(code.to_string())),
            ("text".to_owned(), AttrValue::Text(text.to_owned())),
        ],
        content: Content::None,
    };
    iq(iq_id, "error", Content::Nodes(vec![node]))
}
