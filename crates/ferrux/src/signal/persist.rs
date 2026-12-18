//! Serialização das sessões e das Sender Keys para persistência. Formato
//! próprio do Ferrux em Protobuf, com versão; a leitura valida cada campo e
//! nunca devolve estado parcial.

use std::collections::VecDeque;

use prost::Message;
use zeroize::{Zeroize, Zeroizing};

use super::group::{SenderKeyRecord, SenderKeyState};
use super::ratchet::{ChainKey, MessageKeys};
use super::session::{PendingPreKey, ReceiverChain, Session, SessionState};
use super::{MAX_FORWARD_JUMP, SignalError};
use crate::KeyPair;

/// Versão do formato gravado.
const FORMAT_VERSION: u32 = 1;
const MAX_STATES: usize = 41;
const MAX_CHAINS: usize = 5;

#[derive(Clone, PartialEq, Message)]
struct ChainProto {
    #[prost(bytes = "vec", tag = "1")]
    key: Vec<u8>,
    #[prost(uint32, tag = "2")]
    index: u32,
}

#[derive(Clone, PartialEq, Message)]
struct MessageKeysProto {
    #[prost(bytes = "vec", tag = "1")]
    cipher: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    mac: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    iv: Vec<u8>,
    #[prost(uint32, tag = "4")]
    index: u32,
}

#[derive(Clone, PartialEq, Message)]
struct ReceiverProto {
    #[prost(bytes = "vec", tag = "1")]
    ratchet_key: Vec<u8>,
    #[prost(message, optional, tag = "2")]
    chain: Option<ChainProto>,
    #[prost(message, repeated, tag = "3")]
    skipped: Vec<MessageKeysProto>,
}

#[derive(Clone, PartialEq, Message)]
struct PendingProto {
    #[prost(uint32, optional, tag = "1")]
    pre_key_id: Option<u32>,
    #[prost(uint32, tag = "2")]
    signed_pre_key_id: u32,
    #[prost(bytes = "vec", tag = "3")]
    base_key: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
struct StateProto {
    #[prost(bytes = "vec", tag = "1")]
    local_identity: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    remote_identity: Vec<u8>,
    #[prost(uint32, tag = "3")]
    local_registration: u32,
    #[prost(uint32, tag = "4")]
    remote_registration: u32,
    #[prost(bytes = "vec", tag = "5")]
    root: Vec<u8>,
    #[prost(bytes = "vec", tag = "6")]
    sender_ratchet_secret: Vec<u8>,
    #[prost(message, optional, tag = "7")]
    sender_chain: Option<ChainProto>,
    #[prost(message, repeated, tag = "8")]
    receivers: Vec<ReceiverProto>,
    #[prost(uint32, tag = "9")]
    previous_counter: u32,
    #[prost(message, optional, tag = "10")]
    pending: Option<PendingProto>,
    #[prost(bytes = "vec", tag = "11")]
    alice_base_key: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
struct SessionProto {
    #[prost(uint32, tag = "1")]
    version: u32,
    #[prost(message, repeated, tag = "2")]
    states: Vec<StateProto>,
}

#[derive(Clone, PartialEq, Message)]
struct SkippedSeedProto {
    #[prost(uint32, tag = "1")]
    iteration: u32,
    #[prost(bytes = "vec", tag = "2")]
    seed: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
struct SenderStateProto {
    #[prost(uint32, tag = "1")]
    key_id: u32,
    #[prost(message, optional, tag = "2")]
    chain: Option<ChainProto>,
    #[prost(bytes = "vec", tag = "3")]
    signing_public: Vec<u8>,
    #[prost(bytes = "vec", optional, tag = "4")]
    signing_secret: Option<Vec<u8>>,
    #[prost(message, repeated, tag = "5")]
    skipped: Vec<SkippedSeedProto>,
}

#[derive(Clone, PartialEq, Message)]
struct SenderRecordProto {
    #[prost(uint32, tag = "1")]
    version: u32,
    #[prost(message, repeated, tag = "2")]
    states: Vec<SenderStateProto>,
}

/// Apaga os campos secretos das mensagens intermediárias ao descartá-las.
macro_rules! wipe_on_drop {
    ($($ty:ident { $($field:ident),+ })+) => {$(
        impl Drop for $ty {
            fn drop(&mut self) {
                $(self.$field.zeroize();)+
            }
        }
    )+};
}

wipe_on_drop! {
    ChainProto { key }
    MessageKeysProto { cipher, mac, iv }
    StateProto { root, sender_ratchet_secret }
    SkippedSeedProto { seed }
    SenderStateProto { signing_secret }
}

fn fixed<const N: usize>(bytes: &[u8]) -> Result<[u8; N], SignalError> {
    bytes.try_into().map_err(|_| SignalError::Malformed)
}

fn chain_out(chain: &ChainKey) -> ChainProto {
    ChainProto {
        key: chain.key.to_vec(),
        index: chain.index,
    }
}

fn chain_in(chain: Option<&ChainProto>) -> Result<ChainKey, SignalError> {
    let chain = chain.ok_or(SignalError::Malformed)?;
    Ok(ChainKey {
        key: fixed(&chain.key)?,
        index: chain.index,
    })
}

fn bounded<T>(items: &[T], max: usize) -> Result<&[T], SignalError> {
    if items.len() > max {
        Err(SignalError::Malformed)
    } else {
        Ok(items)
    }
}

fn check_version(version: u32) -> Result<(), SignalError> {
    if version == FORMAT_VERSION {
        Ok(())
    } else {
        Err(SignalError::Malformed)
    }
}

impl Session {
    /// Bytes para guardar. Contêm chaves secretas: cifre antes de gravar.
    pub fn to_bytes(&self) -> Zeroizing<Vec<u8>> {
        let states = self
            .states
            .iter()
            .map(|s| StateProto {
                local_identity: s.local_identity.to_vec(),
                remote_identity: s.remote_identity.to_vec(),
                local_registration: s.local_registration,
                remote_registration: s.remote_registration,
                root: s.root.to_vec(),
                sender_ratchet_secret: s.sender_ratchet.secret_bytes().to_vec(),
                sender_chain: Some(chain_out(&s.sender_chain)),
                receivers: s
                    .receivers
                    .iter()
                    .map(|r| ReceiverProto {
                        ratchet_key: r.ratchet_key.to_vec(),
                        chain: Some(chain_out(&r.chain)),
                        skipped: r
                            .skipped
                            .iter()
                            .map(|k| MessageKeysProto {
                                cipher: k.cipher.to_vec(),
                                mac: k.mac.to_vec(),
                                iv: k.iv.to_vec(),
                                index: k.index,
                            })
                            .collect(),
                    })
                    .collect(),
                previous_counter: s.previous_counter,
                pending: s.pending.as_ref().map(|p| PendingProto {
                    pre_key_id: p.pre_key_id,
                    signed_pre_key_id: p.signed_pre_key_id,
                    base_key: p.base_key.to_vec(),
                }),
                alice_base_key: s.alice_base_key.to_vec(),
            })
            .collect();
        Zeroizing::new(
            SessionProto {
                version: FORMAT_VERSION,
                states,
            }
            .encode_to_vec(),
        )
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SignalError> {
        let proto = SessionProto::decode(bytes).map_err(|_| SignalError::Malformed)?;
        check_version(proto.version)?;
        let mut states = VecDeque::new();
        for s in bounded(&proto.states, MAX_STATES)? {
            let mut receivers = VecDeque::new();
            for r in bounded(&s.receivers, MAX_CHAINS)? {
                let mut skipped = VecDeque::new();
                for k in bounded(&r.skipped, MAX_FORWARD_JUMP as usize)? {
                    skipped.push_back(MessageKeys {
                        cipher: fixed(&k.cipher)?,
                        mac: fixed(&k.mac)?,
                        iv: fixed(&k.iv)?,
                        index: k.index,
                    });
                }
                receivers.push_back(ReceiverChain {
                    ratchet_key: fixed(&r.ratchet_key)?,
                    chain: chain_in(r.chain.as_ref())?,
                    skipped,
                });
            }
            states.push_back(SessionState {
                local_identity: fixed(&s.local_identity)?,
                remote_identity: fixed(&s.remote_identity)?,
                local_registration: s.local_registration,
                remote_registration: s.remote_registration,
                root: fixed(&s.root)?,
                sender_ratchet: KeyPair::from_secret_bytes(fixed(&s.sender_ratchet_secret)?),
                sender_chain: chain_in(s.sender_chain.as_ref())?,
                receivers,
                previous_counter: s.previous_counter,
                pending: s
                    .pending
                    .as_ref()
                    .map(|p| {
                        Ok::<_, SignalError>(PendingPreKey {
                            pre_key_id: p.pre_key_id,
                            signed_pre_key_id: p.signed_pre_key_id,
                            base_key: fixed(&p.base_key)?,
                        })
                    })
                    .transpose()?,
                alice_base_key: fixed(&s.alice_base_key)?,
            });
        }
        Ok(Self { states })
    }
}

impl SenderKeyRecord {
    /// Bytes para guardar. Contêm chaves secretas: cifre antes de gravar.
    pub fn to_bytes(&self) -> Zeroizing<Vec<u8>> {
        let states = self
            .states
            .iter()
            .map(|s| SenderStateProto {
                key_id: s.key_id,
                chain: Some(chain_out(&s.chain)),
                signing_public: s.signing_public.to_vec(),
                signing_secret: s
                    .signing_private
                    .as_ref()
                    .map(|k| k.secret_bytes().to_vec()),
                skipped: s
                    .skipped
                    .iter()
                    .map(|(iteration, seed)| SkippedSeedProto {
                        iteration: *iteration,
                        seed: seed.to_vec(),
                    })
                    .collect(),
            })
            .collect();
        Zeroizing::new(
            SenderRecordProto {
                version: FORMAT_VERSION,
                states,
            }
            .encode_to_vec(),
        )
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SignalError> {
        let proto = SenderRecordProto::decode(bytes).map_err(|_| SignalError::Malformed)?;
        check_version(proto.version)?;
        let mut states = VecDeque::new();
        for s in bounded(&proto.states, MAX_CHAINS)? {
            let mut skipped = VecDeque::new();
            for k in bounded(&s.skipped, MAX_FORWARD_JUMP as usize)? {
                skipped.push_back((k.iteration, Zeroizing::new(fixed(&k.seed)?)));
            }
            states.push_back(SenderKeyState {
                key_id: s.key_id,
                chain: chain_in(s.chain.as_ref())?,
                signing_public: fixed(&s.signing_public)?,
                signing_private: s
                    .signing_secret
                    .as_deref()
                    .map(|k| fixed(k).map(KeyPair::from_secret_bytes))
                    .transpose()?,
                skipped,
            });
        }
        Ok(Self { states })
    }
}
