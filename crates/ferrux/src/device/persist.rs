//! Serialização versionada do `DeviceState` (Protobuf próprio do Ferrux).
//! A leitura valida cada campo e limita as listas; nunca devolve estado parcial.

use std::collections::{BTreeMap, VecDeque};

use prost::Message;
use zeroize::{Zeroize, Zeroizing};

use super::state::{DeviceState, MAX_PRE_KEY_ID, MAX_SEEN, SignedPreKey};
use crate::KeyPair;
use crate::signal::{LocalIdentity, SenderKeyRecord, Session, SignalError};

const FORMAT_VERSION: u32 = 1;
const MAX_PRE_KEYS: usize = 1 << 16;
const MAX_SESSIONS: usize = 1 << 16;

#[derive(Clone, PartialEq, Message)]
struct StateProto {
    #[prost(uint32, tag = "1")]
    version: u32,
    #[prost(bytes = "vec", tag = "2")]
    identity_secret: Vec<u8>,
    #[prost(uint32, tag = "3")]
    registration_id: u32,
    #[prost(uint32, tag = "4")]
    signed_pre_key_id: u32,
    #[prost(bytes = "vec", tag = "5")]
    signed_pre_key_secret: Vec<u8>,
    #[prost(bytes = "vec", tag = "6")]
    signed_pre_key_signature: Vec<u8>,
    #[prost(message, repeated, tag = "7")]
    pre_keys: Vec<PreKeyProto>,
    #[prost(uint32, tag = "8")]
    next_pre_key_id: u32,
    #[prost(message, repeated, tag = "9")]
    sessions: Vec<EntryProto>,
    #[prost(message, repeated, tag = "10")]
    identities: Vec<EntryProto>,
    #[prost(string, repeated, tag = "11")]
    seen: Vec<String>,
    #[prost(message, repeated, tag = "12")]
    sender_keys: Vec<EntryProto>,
}

#[derive(Clone, PartialEq, Message)]
struct PreKeyProto {
    #[prost(uint32, tag = "1")]
    id: u32,
    #[prost(bytes = "vec", tag = "2")]
    secret: Vec<u8>,
}

/// Endereço → bytes (sessão serializada ou chave de identidade).
#[derive(Clone, PartialEq, Message)]
struct EntryProto {
    #[prost(string, tag = "1")]
    address: String,
    #[prost(bytes = "vec", tag = "2")]
    value: Vec<u8>,
}

impl Drop for StateProto {
    fn drop(&mut self) {
        self.identity_secret.zeroize();
        self.signed_pre_key_secret.zeroize();
    }
}

impl Drop for PreKeyProto {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

impl Drop for EntryProto {
    fn drop(&mut self) {
        self.value.zeroize();
    }
}

fn fixed<const N: usize>(bytes: &[u8]) -> Result<[u8; N], SignalError> {
    bytes.try_into().map_err(|_| SignalError::Malformed)
}

fn secret(bytes: &[u8]) -> Result<KeyPair, SignalError> {
    let raw = Zeroizing::new(fixed::<32>(bytes)?);
    Ok(KeyPair::from_secret_bytes(*raw))
}

fn bounded<T>(items: &[T], max: usize) -> Result<&[T], SignalError> {
    if items.len() > max {
        Err(SignalError::Malformed)
    } else {
        Ok(items)
    }
}

fn valid_pre_key_id(id: u32) -> Result<u32, SignalError> {
    if (1..=MAX_PRE_KEY_ID).contains(&id) {
        Ok(id)
    } else {
        Err(SignalError::Malformed)
    }
}

impl DeviceState {
    /// Bytes para guardar. Contêm chaves secretas: use o `EncryptedStore`.
    pub fn to_bytes(&self) -> Zeroizing<Vec<u8>> {
        Zeroizing::new(
            StateProto {
                version: FORMAT_VERSION,
                identity_secret: self.local.identity.secret_bytes().to_vec(),
                registration_id: self.local.registration_id,
                signed_pre_key_id: self.signed_pre_key.id,
                signed_pre_key_secret: self.signed_pre_key.key.secret_bytes().to_vec(),
                signed_pre_key_signature: self.signed_pre_key.signature.to_vec(),
                pre_keys: self
                    .pre_keys
                    .iter()
                    .map(|(id, key)| PreKeyProto {
                        id: *id,
                        secret: key.secret_bytes().to_vec(),
                    })
                    .collect(),
                next_pre_key_id: self.next_pre_key_id,
                sessions: self
                    .sessions
                    .iter()
                    .map(|(address, session)| EntryProto {
                        address: address.clone(),
                        value: session.to_bytes().to_vec(),
                    })
                    .collect(),
                identities: self
                    .identities
                    .iter()
                    .map(|(address, key)| EntryProto {
                        address: address.clone(),
                        value: key.to_vec(),
                    })
                    .collect(),
                seen: self.seen.iter().cloned().collect(),
                sender_keys: self
                    .sender_keys
                    .iter()
                    .map(|(name, record)| EntryProto {
                        address: name.clone(),
                        value: record.to_bytes().to_vec(),
                    })
                    .collect(),
            }
            .encode_to_vec(),
        )
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SignalError> {
        let proto = StateProto::decode(bytes).map_err(|_| SignalError::Malformed)?;
        if proto.version != FORMAT_VERSION {
            return Err(SignalError::Malformed);
        }
        let mut pre_keys = BTreeMap::new();
        for p in bounded(&proto.pre_keys, MAX_PRE_KEYS)? {
            pre_keys.insert(valid_pre_key_id(p.id)?, secret(&p.secret)?);
        }
        let mut sessions = BTreeMap::new();
        for e in bounded(&proto.sessions, MAX_SESSIONS)? {
            sessions.insert(e.address.clone(), Session::from_bytes(&e.value)?);
        }
        let mut sender_keys = BTreeMap::new();
        for e in bounded(&proto.sender_keys, MAX_SESSIONS)? {
            sender_keys.insert(e.address.clone(), SenderKeyRecord::from_bytes(&e.value)?);
        }
        let mut identities = BTreeMap::new();
        for e in bounded(&proto.identities, MAX_SESSIONS)? {
            identities.insert(e.address.clone(), fixed(&e.value)?);
        }
        Ok(Self {
            local: LocalIdentity {
                identity: secret(&proto.identity_secret)?,
                registration_id: proto.registration_id,
            },
            signed_pre_key: SignedPreKey {
                id: valid_pre_key_id(proto.signed_pre_key_id)?,
                key: secret(&proto.signed_pre_key_secret)?,
                signature: fixed(&proto.signed_pre_key_signature)?,
            },
            pre_keys,
            next_pre_key_id: valid_pre_key_id(proto.next_pre_key_id)?,
            sessions,
            identities,
            sender_keys,
            seen: bounded(&proto.seen, MAX_SEEN)?
                .iter()
                .cloned()
                .collect::<VecDeque<_>>(),
        })
    }
}
