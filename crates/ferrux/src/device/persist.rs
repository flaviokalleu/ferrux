//! Serialização versionada do `DeviceState` (Protobuf próprio do Ferrux).
//! A leitura valida cada campo e limita os mapas; nunca devolve estado parcial.
//!
//! Um delta ([`DeviceState::delta_from`]) usa a mesma mensagem: campos simples
//! inteiros, e nos mapas só as entradas que mudaram ou foram removidas
//! (`removed`). Como o Protobuf junta mensagens concatenadas (repetidos se
//! acumulam, simples ficam com o último valor), `estado ++ delta ++ delta…`
//! se lê como o estado atual: a leitura aplica as entradas em ordem.

use std::cmp::Ordering;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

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
    #[prost(bool, tag = "5")]
    removed: bool,
}

#[derive(Clone, PartialEq, Message)]
struct PreKeyProto {
    #[prost(uint32, tag = "1")]
    id: u32,
    #[prost(bytes = "vec", tag = "2")]
    secret: Vec<u8>,
    #[prost(bool, tag = "3")]
    removed: bool,
}

/// Endereço → bytes (sessão serializada ou chave de identidade).
#[derive(Clone, PartialEq, Message)]
struct EntryProto {
    #[prost(string, tag = "1")]
    address: String,
    #[prost(bytes = "vec", tag = "2")]
    value: Vec<u8>,
    #[prost(bool, tag = "3")]
    removed: bool,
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

/// Entradas de `new` novas ou diferentes de `old` (`Some`) e chaves que
/// saíram (`None`), em ordem de chave.
fn changes<'a, K: Ord, V>(
    old: &'a BTreeMap<K, V>,
    new: &'a BTreeMap<K, V>,
    same: impl Fn(&V, &V) -> bool,
) -> Vec<(&'a K, Option<&'a V>)> {
    let mut out = Vec::new();
    let (mut a, mut b) = (old.iter().peekable(), new.iter().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return out,
            (Some((k, _)), None) => {
                out.push((k, None));
                a.next();
            }
            (None, Some((k, v))) => {
                out.push((k, Some(v)));
                b.next();
            }
            (Some((ka, va)), Some((kb, vb))) => match ka.cmp(kb) {
                Ordering::Less => {
                    out.push((ka, None));
                    a.next();
                }
                Ordering::Greater => {
                    out.push((kb, Some(vb)));
                    b.next();
                }
                Ordering::Equal => {
                    if !same(va, vb) {
                        out.push((kb, Some(vb)));
                    }
                    a.next();
                    b.next();
                }
            },
        }
    }
}

fn entry(address: &str, value: Option<Vec<u8>>) -> EntryProto {
    EntryProto {
        address: address.to_owned(),
        removed: value.is_none(),
        value: value.unwrap_or_default(),
    }
}

/// IDs vistos que `new` tem depois do último de `old` (a fila só cresce no
/// fim e perde do começo).
fn new_seen(old: &VecDeque<String>, new: &VecDeque<String>) -> Vec<String> {
    let start = old
        .back()
        .and_then(|last| new.iter().rposition(|k| k == last))
        .map_or(0, |at| at + 1);
    new.iter().skip(start).cloned().collect()
}

impl DeviceState {
    /// Bytes para guardar. Contêm chaves secretas: use o `EncryptedStore`.
    pub fn to_bytes(&self) -> Zeroizing<Vec<u8>> {
        Zeroizing::new(self.proto(None).encode_to_vec())
    }

    /// O que mudou desde `old`: concatenado aos bytes de `old` (ou a outro
    /// delta que termine em `old`), se lê como `self`. Custa o tamanho da
    /// mudança, mais uma comparação de ponteiros por entrada.
    pub(crate) fn delta_from(&self, old: &DeviceState) -> Zeroizing<Vec<u8>> {
        Zeroizing::new(self.proto(Some(old)).encode_to_vec())
    }

    fn proto(&self, old: Option<&DeviceState>) -> StateProto {
        // Sem estado anterior, tudo é novo: compara com mapas vazios.
        let (no_pre_keys, no_sessions, no_identities, no_sender_keys) = (
            BTreeMap::new(),
            BTreeMap::new(),
            BTreeMap::new(),
            BTreeMap::new(),
        );
        let (no_lids, no_contacts, no_seen) = (BTreeMap::new(), BTreeMap::new(), VecDeque::new());
        let old_pre_keys = old.map_or(&no_pre_keys, |o| &o.pre_keys);
        let old_sessions = old.map_or(&no_sessions, |o| &o.sessions);
        let old_identities = old.map_or(&no_identities, |o| &o.identities);
        let old_sender_keys = old.map_or(&no_sender_keys, |o| &o.sender_keys);
        let old_lids = old.map_or(&no_lids, |o| &o.lid_by_pn);
        let old_contacts = old.map_or(&no_contacts, |o| &o.contacts);
        let old_seen = old.map_or(&no_seen, |o| &o.seen);
        StateProto {
            version: FORMAT_VERSION,
            identity_secret: self.local.identity.secret_bytes().to_vec(),
            registration_id: self.local.registration_id,
            signed_pre_key_id: self.signed_pre_key.id,
            signed_pre_key_secret: self.signed_pre_key.key.secret_bytes().to_vec(),
            signed_pre_key_signature: self.signed_pre_key.signature.to_vec(),
            pre_keys: changes(old_pre_keys, &self.pre_keys, |a, b| {
                a.public() == b.public()
            })
            .into_iter()
            .map(|(id, key)| PreKeyProto {
                id: *id,
                removed: key.is_none(),
                secret: key.map(|k| k.secret_bytes().to_vec()).unwrap_or_default(),
            })
            .collect(),
            next_pre_key_id: self.next_pre_key_id,
            sessions: changes(old_sessions, &self.sessions, Arc::ptr_eq)
                .into_iter()
                .map(|(a, v)| entry(a, v.map(|s| s.to_bytes().to_vec())))
                .collect(),
            identities: changes(old_identities, &self.identities, |a, b| a == b)
                .into_iter()
                .map(|(a, v)| entry(a, v.map(|k| k.to_vec())))
                .collect(),
            seen: new_seen(old_seen, &self.seen),
            sender_keys: changes(old_sender_keys, &self.sender_keys, Arc::ptr_eq)
                .into_iter()
                .map(|(a, v)| entry(a, v.map(|r| r.to_bytes().to_vec())))
                .collect(),
            account: self.account.clone(),
            own_pn: self.own_pn.clone(),
            own_lid: self.own_lid.clone(),
            lid_map: changes(old_lids, &self.lid_by_pn, |a, b| a == b)
                .into_iter()
                .map(|(pn, lid)| entry(pn, lid.map(|l| l.as_bytes().to_vec())))
                .collect(),
            contacts: changes(old_contacts, &self.contacts, |a, b| a == b)
                .into_iter()
                .map(|(jid, names)| {
                    let names = names.cloned();
                    ContactProto {
                        jid: jid.clone(),
                        removed: names.is_none(),
                        first_name: names
                            .as_ref()
                            .map(|n| n.first_name.clone())
                            .unwrap_or_default(),
                        full_name: names
                            .as_ref()
                            .map(|n| n.full_name.clone())
                            .unwrap_or_default(),
                        push_name: names.map(|n| n.push_name).unwrap_or_default(),
                    }
                })
                .collect(),
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SignalError> {
        let proto = StateProto::decode(bytes).map_err(|_| SignalError::Malformed)?;
        if proto.version != FORMAT_VERSION {
            return Err(SignalError::Malformed);
        }
        // Entradas aplicadas em ordem: a última vence e `removed` apaga.
        let mut pre_keys = BTreeMap::new();
        for p in &proto.pre_keys {
            let id = valid_pre_key_id(p.id)?;
            if p.removed {
                pre_keys.remove(&id);
            } else {
                pre_keys.insert(id, secret(&p.secret)?);
            }
        }
        let sessions = apply(&proto.sessions, MAX_SESSIONS, |v| {
            Ok(Arc::new(Session::from_bytes(v)?))
        })?;
        let sender_keys = apply(&proto.sender_keys, MAX_SESSIONS, |v| {
            Ok(Arc::new(SenderKeyRecord::from_bytes(v)?))
        })?;
        let identities = apply(&proto.identities, MAX_SESSIONS, |v| fixed(v))?;
        let mut lid_by_pn: BTreeMap<String, String> = BTreeMap::new();
        let mut pn_by_lid: BTreeMap<String, String> = BTreeMap::new();
        for e in &proto.lid_map {
            // Mantém o 1:1: o par novo tira o antigo dos dois lados.
            if let Some(old_lid) = lid_by_pn.remove(&e.address) {
                pn_by_lid.remove(&old_lid);
            }
            if e.removed {
                continue;
            }
            let lid = String::from_utf8(e.value.clone()).map_err(|_| SignalError::Malformed)?;
            if let Some(old_pn) = pn_by_lid.remove(&lid) {
                lid_by_pn.remove(&old_pn);
            }
            pn_by_lid.insert(lid.clone(), e.address.clone());
            lid_by_pn.insert(e.address.clone(), lid);
        }
        let mut contacts = BTreeMap::new();
        for c in &proto.contacts {
            if c.removed {
                contacts.remove(&c.jid);
            } else {
                let names = super::contacts::ContactNames {
                    first_name: c.first_name.clone(),
                    full_name: c.full_name.clone(),
                    push_name: c.push_name.clone(),
                };
                contacts.insert(c.jid.clone(), names);
            }
        }
        if pre_keys.len() > MAX_PRE_KEYS
            || lid_by_pn.len() > super::lid::MAX_LID_MAPPINGS
            || contacts.len() > super::contacts::MAX_CONTACTS
        {
            return Err(SignalError::Malformed);
        }
        let skip_seen = proto.seen.len().saturating_sub(MAX_SEEN);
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
            seen: proto
                .seen
                .iter()
                .skip(skip_seen)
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

/// Aplica entradas em ordem (`removed` apaga) e limita o mapa final a `max`.
fn apply<V>(
    entries: &[EntryProto],
    max: usize,
    parse: impl Fn(&[u8]) -> Result<V, SignalError>,
) -> Result<BTreeMap<String, V>, SignalError> {
    let mut map = BTreeMap::new();
    for e in entries {
        if e.removed {
            map.remove(&e.address);
        } else {
            map.insert(e.address.clone(), parse(&e.value)?);
        }
    }
    if map.len() > max {
        return Err(SignalError::Malformed);
    }
    Ok(map)
}
