//! Sender Keys para grupos (libsignal `groups/`): distribuição da chave,
//! cifra com assinatura XEdDSA e cadeia por iteração.

use std::collections::VecDeque;
use std::fmt;

use prost::Message;
use zeroize::Zeroizing;

use super::message::{
    SIGNATURE_LEN, SenderKeyDistributionProto, SenderKeyMessageProto, split_version, with_version,
};
use super::ratchet::{self, ChainKey};
use super::{MAX_FORWARD_JUMP, SignalError, parse_public, serialize_public};
use crate::KeyPair;

/// Estados guardados por remetente (libsignal `maxStates`).
const MAX_STATES: usize = 5;

/// `SenderKeyDistributionMessage`: enviada a cada membro por sessão 1:1.
#[derive(Clone, PartialEq, Eq)]
pub struct SenderKeyDistribution {
    pub key_id: u32,
    pub iteration: u32,
    pub chain_key: [u8; 32],
    pub signing_key: [u8; 32],
}

impl fmt::Debug for SenderKeyDistribution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SenderKeyDistribution")
            .field("key_id", &self.key_id)
            .field("iteration", &self.iteration)
            .finish_non_exhaustive()
    }
}

impl SenderKeyDistribution {
    pub fn parse(bytes: &[u8]) -> Result<Self, SignalError> {
        let proto = SenderKeyDistributionProto::decode(split_version(bytes)?)
            .map_err(|_| SignalError::Malformed)?;
        let (Some(key_id), Some(iteration), Some(chain_key), Some(signing_key)) = (
            proto.id,
            proto.iteration,
            proto.chain_key,
            proto.signing_key,
        ) else {
            return Err(SignalError::Malformed);
        };
        Ok(Self {
            key_id,
            iteration,
            chain_key: chain_key.try_into().map_err(|_| SignalError::Malformed)?,
            signing_key: parse_public(&signing_key)?,
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        with_version(&SenderKeyDistributionProto {
            id: Some(self.key_id),
            iteration: Some(self.iteration),
            chain_key: Some(self.chain_key.to_vec()),
            signing_key: Some(serialize_public(&self.signing_key).to_vec()),
        })
    }
}

#[derive(Clone)]
pub(super) struct SenderKeyState {
    pub(super) key_id: u32,
    pub(super) chain: ChainKey,
    pub(super) signing_public: [u8; 32],
    pub(super) signing_private: Option<KeyPair>,
    pub(super) skipped: VecDeque<(u32, Zeroizing<[u8; 32]>)>,
}

impl SenderKeyState {
    fn seed_at(&mut self, iteration: u32) -> Result<Zeroizing<[u8; 32]>, SignalError> {
        if iteration < self.chain.index {
            let position = self
                .skipped
                .iter()
                .position(|(i, _)| *i == iteration)
                .ok_or(SignalError::Duplicate)?;
            return self
                .skipped
                .remove(position)
                .map(|(_, seed)| seed)
                .ok_or(SignalError::Duplicate);
        }
        if iteration - self.chain.index > MAX_FORWARD_JUMP {
            return Err(SignalError::TooFarAhead);
        }
        while self.chain.index < iteration {
            self.skipped
                .push_back((self.chain.index, self.chain.message_seed()));
            if self.skipped.len() > MAX_FORWARD_JUMP as usize {
                self.skipped.pop_front();
            }
            self.chain = self.chain.next()?;
        }
        let seed = self.chain.message_seed();
        self.chain = self.chain.next()?;
        Ok(seed)
    }
}

/// Chaves de grupo de um remetente: o estado atual primeiro.
#[derive(Clone, Default)]
pub struct SenderKeyRecord {
    pub(super) states: VecDeque<SenderKeyState>,
}

impl fmt::Debug for SenderKeyRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SenderKeyRecord")
            .field("states", &self.states.len())
            .finish()
    }
}

impl SenderKeyRecord {
    fn add(&mut self, state: SenderKeyState) {
        self.states.retain(|s| s.key_id != state.key_id);
        self.states.push_front(state);
        self.states.truncate(MAX_STATES);
    }

    /// Cria a chave própria para enviar ao grupo. `key_id` e `chain_key` são
    /// aleatórios; `signing` é um par novo.
    pub fn create_own(key_id: u32, chain_key: [u8; 32], signing: KeyPair) -> Self {
        let mut record = Self::default();
        record.add(SenderKeyState {
            key_id,
            chain: ChainKey {
                key: chain_key,
                index: 0,
            },
            signing_public: *signing.public(),
            signing_private: Some(signing),
            skipped: VecDeque::new(),
        });
        record
    }

    /// Distribuição do estado atual, para enviar aos membros.
    pub fn distribution(&self) -> Option<SenderKeyDistribution> {
        self.states.front().map(|s| SenderKeyDistribution {
            key_id: s.key_id,
            iteration: s.chain.index,
            chain_key: s.chain.key,
            signing_key: s.signing_public,
        })
    }

    /// Registra a chave recebida de outro membro.
    pub fn process(&mut self, distribution: &SenderKeyDistribution) {
        self.add(SenderKeyState {
            key_id: distribution.key_id,
            chain: ChainKey {
                key: distribution.chain_key,
                index: distribution.iteration,
            },
            signing_public: distribution.signing_key,
            signing_private: None,
            skipped: VecDeque::new(),
        });
    }

    /// Cifra e assina (`type="skmsg"`). `random` são 64 bytes novos.
    pub fn encrypt(&mut self, plaintext: &[u8], random: &[u8; 64]) -> Result<Vec<u8>, SignalError> {
        let state = self.states.front_mut().ok_or(SignalError::NoSession)?;
        let signing = state
            .signing_private
            .as_ref()
            .ok_or(SignalError::NoSession)?;
        let next_chain = state.chain.next()?;
        let (iv, key) = ratchet::group_message_keys(&state.chain.message_seed());
        let mut message = with_version(&SenderKeyMessageProto {
            id: Some(state.key_id),
            iteration: Some(state.chain.index),
            ciphertext: Some(ratchet::cbc_encrypt(&key, &iv, plaintext)),
        });
        let signature = signing.sign(&message, random);
        message.extend_from_slice(&signature);
        state.chain = next_chain;
        Ok(message)
    }

    /// Confere a assinatura e decifra uma `skmsg`.
    pub fn decrypt(&mut self, bytes: &[u8]) -> Result<Vec<u8>, SignalError> {
        if bytes.len() < 1 + SIGNATURE_LEN {
            return Err(SignalError::Malformed);
        }
        let (signed, signature) = bytes.split_at(bytes.len() - SIGNATURE_LEN);
        let proto = SenderKeyMessageProto::decode(split_version(signed)?)
            .map_err(|_| SignalError::Malformed)?;
        let (Some(key_id), Some(iteration), Some(ciphertext)) =
            (proto.id, proto.iteration, proto.ciphertext)
        else {
            return Err(SignalError::Malformed);
        };
        let index = self
            .states
            .iter()
            .position(|s| s.key_id == key_id)
            .ok_or(SignalError::NoSession)?;
        let mut state = self.states[index].clone();
        let signature: &[u8; 64] = signature.try_into().map_err(|_| SignalError::Malformed)?;
        if !crate::xeddsa::verify(&state.signing_public, signed, signature) {
            return Err(SignalError::BadSignature);
        }
        let (iv, key) = ratchet::group_message_keys(&*state.seed_at(iteration)?);
        let plaintext = ratchet::cbc_decrypt(&key, &iv, &ciphertext)?;
        self.states[index] = state;
        Ok(plaintext)
    }
}
