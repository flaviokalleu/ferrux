//! Serialização versionada do `DeviceState` (Protobuf próprio do Ferrux).
//! A leitura valida cada campo e limita as listas; nunca devolve estado parcial.

use std::collections::{BTreeMap, VecDeque};

use prost::Message;
use zeroize::{Zeroize, Zeroizing};

use super::state::{DeviceState, MAX_PRE_KEY_ID, MAX_SEEN, SignedPreKey};
use crate::KeyPair;
use crate::signal::{LocalIdentity, SenderKeyRecord, Session, SignalError};

const FORMAT_VERSION: u32 = 1;
/// `ADVSignedDeviceIdentity` tem poucas centenas de bytes.
const MAX_ACCOUNT_LEN: usize = 4096;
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
    #[prost(bytes = "vec", optional, tag = "13")]
    account: Option<Vec<u8>>,
    /// `address` = usuário PN, `value` = usuário LID (UTF-8).
    #[prost(message, repeated, tag = "14")]
    lid_map: Vec<EntryProto>,
    #[prost(message, repeated, tag = "15")]
    contacts: Vec<ContactProto>,
    #[prost(string, optional, tag = "16")]
    own_pn: Option<String>,
    #[prost(string, optional, tag = "17")]
    own_lid: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
struct ContactProto {
    /// `usuario@servidor`.
    #[prost(string, tag = "1")]
    jid: String,
    #[prost(string, tag = "2")]
    first_name: String,
    #[prost(string, tag = "3")]
    full_name: String,
    #[prost(string, tag = "4")]
    push_name: String,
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

/// Usuário próprio gravado: números e LIDs têm poucos dígitos.
fn own_user(user: &Option<String>) -> Result<Option<String>, SignalError> {
    match user {
        Some(u) if u.is_empty() || u.len() > 32 || !u.bytes().all(|b| b.is_ascii_digit()) => {
            Err(SignalError::Malformed)
        }
        other => Ok(other.clone()),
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
                account: self.account.clone(),
                own_pn: self.own_pn.clone(),
                own_lid: self.own_lid.clone(),
                lid_map: self
                    .lid_by_pn
                    .iter()
                    .map(|(pn, lid)| EntryProto {
                        address: pn.clone(),
                        value: lid.as_bytes().to_vec(),
                    })
                    .collect(),
                contacts: self
                    .contacts
                    .iter()
                    .map(|(jid, names)| ContactProto {
                        jid: jid.clone(),
                        first_name: names.first_name.clone(),
                        full_name: names.full_name.clone(),
                        push_name: names.push_name.clone(),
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
        let mut lid_by_pn = BTreeMap::new();
        let mut pn_by_lid = BTreeMap::new();
        for e in bounded(&proto.lid_map, super::lid::MAX_LID_MAPPINGS)? {
            let lid = String::from_utf8(e.value.clone()).map_err(|_| SignalError::Malformed)?;
            // Par repetido de um lado quebraria o 1:1: arquivo inválido.
            if pn_by_lid.insert(lid.clone(), e.address.clone()).is_some()
                || lid_by_pn.insert(e.address.clone(), lid).is_some()
            {
                return Err(SignalError::Malformed);
            }
        }
        let contacts = bounded(&proto.contacts, super::contacts::MAX_CONTACTS)?
            .iter()
            .map(|c| {
                let names = super::contacts::ContactNames {
                    first_name: c.first_name.clone(),
                    full_name: c.full_name.clone(),
                    push_name: c.push_name.clone(),
                };
                (c.jid.clone(), names)
            })
            .collect();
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
            account: match &proto.account {
                Some(account) if account.len() > MAX_ACCOUNT_LEN => {
                    return Err(SignalError::Malformed);
                }
                account => account.clone(),
            },
            lid_by_pn,
            pn_by_lid,
            contacts,
            own_pn: own_user(&proto.own_pn)?,
            own_lid: own_user(&proto.own_lid)?,
        })
    }
}
