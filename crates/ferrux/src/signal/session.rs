//! Sessões 1:1: X3DH e Double Ratchet no formato da libsignal
//! (`session/SessionBuilder.go`, `session/SessionCipher.go`,
//! `ratchet/Ratchet.go`).

use std::collections::VecDeque;
use std::fmt;

use super::message::{MAC_LEN, PreKeySignalMessage, SignalMessage};
use hmac::Mac;

use super::ratchet::{self, ChainKey, MessageKeys};
use super::{MAX_FORWARD_JUMP, SignalError, serialize_public, verify_prekey};
use crate::KeyPair;

/// Cadeias de recebimento guardadas por sessão (libsignal `maxReceiverChains`).
const MAX_RECEIVER_CHAINS: usize = 5;
/// Estados antigos guardados (libsignal `archivedStatesMaxLength`).
const MAX_ARCHIVED_STATES: usize = 40;

/// Identidade local do dispositivo.
#[derive(Clone)]
pub struct LocalIdentity {
    pub identity: KeyPair,
    pub registration_id: u32,
}

impl fmt::Debug for LocalIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LocalIdentity(..)")
    }
}

/// Pacote de prekeys de um destinatário (nó `user` da consulta de chaves).
#[derive(Clone, PartialEq, Eq)]
pub struct PreKeyBundle {
    pub registration_id: u32,
    pub identity_key: [u8; 32],
    pub signed_pre_key_id: u32,
    pub signed_pre_key: [u8; 32],
    pub signed_pre_key_signature: [u8; 64],
    pub pre_key: Option<(u32, [u8; 32])>,
}

impl fmt::Debug for PreKeyBundle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreKeyBundle")
            .field("signed_pre_key_id", &self.signed_pre_key_id)
            .field("pre_key_id", &self.pre_key.map(|(id, _)| id))
            .finish_non_exhaustive()
    }
}

/// Mensagem cifrada pronta para o nó `enc`.
#[derive(Clone, PartialEq, Eq)]
pub enum Encrypted {
    /// `type="pkmsg"`: ainda sem resposta do destinatário.
    PreKey(Vec<u8>),
    /// `type="msg"`.
    Whisper(Vec<u8>),
}

impl Encrypted {
    pub fn bytes(&self) -> &[u8] {
        match self {
            Self::PreKey(b) | Self::Whisper(b) => b,
        }
    }

    /// Valor do atributo `type` do nó `enc`.
    pub fn enc_type(&self) -> &'static str {
        match self {
            Self::PreKey(_) => "pkmsg",
            Self::Whisper(_) => "msg",
        }
    }
}

impl fmt::Debug for Encrypted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Encrypted({}, {} bytes)",
            self.enc_type(),
            self.bytes().len()
        )
    }
}

/// Resultado de decifrar uma `pkmsg`.
pub struct Decrypted {
    pub plaintext: Vec<u8>,
    /// Prekey de uso único consumida: o chamador deve apagá-la.
    pub used_pre_key: Option<u32>,
}

impl fmt::Debug for Decrypted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Decrypted")
            .field("plaintext_len", &self.plaintext.len())
            .field("used_pre_key", &self.used_pre_key)
            .finish()
    }
}

#[derive(Clone)]
pub(super) struct ReceiverChain {
    pub(super) ratchet_key: [u8; 32],
    pub(super) chain: ChainKey,
    pub(super) skipped: VecDeque<MessageKeys>,
}

#[derive(Clone)]
pub(super) struct PendingPreKey {
    pub(super) pre_key_id: Option<u32>,
    pub(super) signed_pre_key_id: u32,
    pub(super) base_key: [u8; 32],
}

#[derive(Clone)]
pub(super) struct SessionState {
    pub(super) local_identity: [u8; 32],
    pub(super) remote_identity: [u8; 32],
    pub(super) local_registration: u32,
    pub(super) remote_registration: u32,
    pub(super) root: [u8; 32],
    pub(super) sender_ratchet: KeyPair,
    pub(super) sender_chain: ChainKey,
    pub(super) receivers: VecDeque<ReceiverChain>,
    pub(super) previous_counter: u32,
    pub(super) pending: Option<PendingPreKey>,
    pub(super) alice_base_key: [u8; 32],
}

impl Drop for SessionState {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.root);
    }
}

/// Sessão com um dispositivo: o estado atual e até 40 anteriores.
#[derive(Clone, Default)]
pub struct Session {
    pub(super) states: VecDeque<SessionState>,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("states", &self.states.len())
            .finish()
    }
}

impl Session {
    pub fn has_session(&self) -> bool {
        !self.states.is_empty()
    }

    /// Registration ID do outro lado na sessão atual.
    pub fn remote_registration_id(&self) -> Option<u32> {
        self.states.front().map(|s| s.remote_registration)
    }

    /// Chave de identidade do outro lado na sessão atual.
    pub fn remote_identity(&self) -> Option<&[u8; 32]> {
        self.states.front().map(|s| &s.remote_identity)
    }

    fn promote(&mut self, state: SessionState) {
        self.states.push_front(state);
        self.states.truncate(MAX_ARCHIVED_STATES + 1);
    }

    /// Inicia uma sessão a partir do pacote do destinatário (lado Alice do
    /// X3DH). `base_key` e `ratchet_key` devem ser chaves novas.
    pub fn initiate(
        &mut self,
        local: &LocalIdentity,
        bundle: &PreKeyBundle,
        base_key: KeyPair,
        ratchet_key: KeyPair,
    ) -> Result<(), SignalError> {
        if !verify_prekey(
            &bundle.identity_key,
            &bundle.signed_pre_key,
            &bundle.signed_pre_key_signature,
        ) {
            return Err(SignalError::BadSignature);
        }
        let dh1 = ratchet::dh(&local.identity, &bundle.signed_pre_key)?;
        let dh2 = ratchet::dh(&base_key, &bundle.identity_key)?;
        let dh3 = ratchet::dh(&base_key, &bundle.signed_pre_key)?;
        let dh4 = bundle
            .pre_key
            .map(|(_, key)| ratchet::dh(&base_key, &key))
            .transpose()?;
        let mut secrets = vec![&*dh1, &*dh2, &*dh3];
        secrets.extend(dh4.as_deref());
        let (root, receiving) = ratchet::derive_initial(&secrets);
        let (root, sending) = ratchet::ratchet_root(&root, &ratchet_key, &bundle.signed_pre_key)?;

        self.promote(SessionState {
            local_identity: *local.identity.public(),
            remote_identity: bundle.identity_key,
            local_registration: local.registration_id,
            remote_registration: bundle.registration_id,
            root,
            sender_ratchet: ratchet_key,
            sender_chain: sending,
            receivers: VecDeque::from([ReceiverChain {
                ratchet_key: bundle.signed_pre_key,
                chain: receiving,
                skipped: VecDeque::new(),
            }]),
            previous_counter: 0,
            pending: Some(PendingPreKey {
                pre_key_id: bundle.pre_key.map(|(id, _)| id),
                signed_pre_key_id: bundle.signed_pre_key_id,
                base_key: *base_key.public(),
            }),
            alice_base_key: *base_key.public(),
        });
        Ok(())
    }

    /// Cifra com o estado atual. Enquanto o outro lado não responder, sai
    /// como `pkmsg`.
    pub fn encrypt(&mut self, plaintext: &[u8]) -> Result<Encrypted, SignalError> {
        let state = self.states.front_mut().ok_or(SignalError::NoSession)?;
        let next_chain = state.sender_chain.next()?;
        let keys = state.sender_chain.message_keys();
        let ciphertext = ratchet::cbc_encrypt(&keys.cipher, &keys.iv, plaintext);
        let mut message = SignalMessage::encode_unsigned(
            state.sender_ratchet.public(),
            keys.index,
            state.previous_counter,
            ciphertext,
        );
        let mac = ratchet::hmac(
            &keys.mac,
            &[
                &serialize_public(&state.local_identity),
                &serialize_public(&state.remote_identity),
                &message,
            ],
        )
        .finalize()
        .into_bytes();
        message.extend_from_slice(&mac[..MAC_LEN]);
        state.sender_chain = next_chain;

        Ok(match &state.pending {
            Some(pending) => Encrypted::PreKey(PreKeySignalMessage::encode(
                state.local_registration,
                pending.pre_key_id,
                pending.signed_pre_key_id,
                &pending.base_key,
                &state.local_identity,
                message,
            )),
            None => Encrypted::Whisper(message),
        })
    }

    /// Decifra uma `msg`. Tenta o estado atual e depois os anteriores; o
    /// estado que decifrar passa a ser o atual. `new_ratchet` é chamado
    /// quando a mensagem traz uma catraca nova.
    pub fn decrypt_message(
        &mut self,
        bytes: &[u8],
        new_ratchet: &mut dyn FnMut() -> KeyPair,
    ) -> Result<Vec<u8>, SignalError> {
        let message = SignalMessage::parse(bytes)?;
        let mut first_error = SignalError::NoSession;
        for index in 0..self.states.len() {
            let mut state = self.states[index].clone();
            match state.decrypt(&message, new_ratchet) {
                Ok(plaintext) => {
                    self.states.remove(index);
                    self.states.push_front(state);
                    return Ok(plaintext);
                }
                Err(err) if index == 0 => first_error = err,
                Err(_) => {}
            }
        }
        Err(first_error)
    }

    /// Decifra uma `pkmsg` (lado Bob do X3DH). Reaproveita o estado se a
    /// mesma chave base já foi vista; senão cria um novo com as prekeys
    /// devolvidas por `signed_pre_key` e `one_time_pre_key`. `is_trusted`
    /// decide sobre a identidade do remetente antes de qualquer mudança.
    pub fn decrypt_prekey_message(
        &mut self,
        bytes: &[u8],
        local: &LocalIdentity,
        signed_pre_key: impl FnOnce(u32) -> Option<KeyPair>,
        one_time_pre_key: impl FnOnce(u32) -> Option<KeyPair>,
        is_trusted: impl FnOnce(&[u8; 32]) -> bool,
        new_ratchet: &mut dyn FnMut() -> KeyPair,
    ) -> Result<Decrypted, SignalError> {
        let message = PreKeySignalMessage::parse(bytes)?;
        if !is_trusted(&message.identity_key) {
            return Err(SignalError::UntrustedIdentity);
        }
        if let Some(index) = self.states.iter().position(|s| {
            s.alice_base_key == message.base_key && s.remote_identity == message.identity_key
        }) {
            let mut state = self.states[index].clone();
            let plaintext = state.decrypt(&message.message, new_ratchet)?;
            self.states.remove(index);
            self.states.push_front(state);
            return Ok(Decrypted {
                plaintext,
                used_pre_key: None,
            });
        }

        let signed = signed_pre_key(message.signed_pre_key_id).ok_or(SignalError::MissingPreKey)?;
        let one_time = match message.pre_key_id {
            Some(id) => Some(one_time_pre_key(id).ok_or(SignalError::MissingPreKey)?),
            None => None,
        };
        let dh1 = ratchet::dh(&signed, &message.identity_key)?;
        let dh2 = ratchet::dh(&local.identity, &message.base_key)?;
        let dh3 = ratchet::dh(&signed, &message.base_key)?;
        let dh4 = one_time
            .as_ref()
            .map(|k| ratchet::dh(k, &message.base_key))
            .transpose()?;
        let mut secrets = vec![&*dh1, &*dh2, &*dh3];
        secrets.extend(dh4.as_deref());
        let (root, chain) = ratchet::derive_initial(&secrets);

        let mut state = SessionState {
            local_identity: *local.identity.public(),
            remote_identity: message.identity_key,
            local_registration: local.registration_id,
            remote_registration: message.registration_id,
            root,
            sender_ratchet: signed,
            sender_chain: chain,
            receivers: VecDeque::new(),
            previous_counter: 0,
            pending: None,
            alice_base_key: message.base_key,
        };
        let plaintext = state.decrypt(&message.message, new_ratchet)?;
        self.promote(state);
        Ok(Decrypted {
            plaintext,
            used_pre_key: message.pre_key_id,
        })
    }
}

impl SessionState {
    fn decrypt(
        &mut self,
        message: &SignalMessage,
        new_ratchet: &mut dyn FnMut() -> KeyPair,
    ) -> Result<Vec<u8>, SignalError> {
        let chain_index = match self
            .receivers
            .iter()
            .position(|c| c.ratchet_key == message.ratchet_key)
        {
            Some(index) => index,
            None => self.ratchet_step(&message.ratchet_key, new_ratchet)?,
        };
        let keys = self.receivers[chain_index].message_keys_at(message.counter)?;
        let mac = ratchet::hmac(
            &keys.mac,
            &[
                &serialize_public(&self.remote_identity),
                &serialize_public(&self.local_identity),
                &message.mac_input,
            ],
        );
        mac.verify_truncated_left(&message.mac)
            .map_err(|_| SignalError::BadMac)?;
        let plaintext = ratchet::cbc_decrypt(&keys.cipher, &keys.iv, &message.ciphertext)?;
        // O outro lado respondeu: a sessão está confirmada.
        self.pending = None;
        Ok(plaintext)
    }

    /// Passo DH do Double Ratchet. Devolve o índice da nova cadeia de recebimento.
    fn ratchet_step(
        &mut self,
        their_ratchet: &[u8; 32],
        new_ratchet: &mut dyn FnMut() -> KeyPair,
    ) -> Result<usize, SignalError> {
        let (root, receiving) =
            ratchet::ratchet_root(&self.root, &self.sender_ratchet, their_ratchet)?;
        let ours = new_ratchet();
        let (root, sending) = ratchet::ratchet_root(&root, &ours, their_ratchet)?;
        self.root = root;
        self.receivers.push_front(ReceiverChain {
            ratchet_key: *their_ratchet,
            chain: receiving,
            skipped: VecDeque::new(),
        });
        self.receivers.truncate(MAX_RECEIVER_CHAINS);
        // Como a especificação; a libsignal em Go estoura para u32::MAX quando o índice é 0.
        self.previous_counter = self.sender_chain.index.saturating_sub(1);
        self.sender_ratchet = ours;
        self.sender_chain = sending;
        Ok(0)
    }
}

impl ReceiverChain {
    fn message_keys_at(&mut self, counter: u32) -> Result<MessageKeys, SignalError> {
        if counter < self.chain.index {
            let position = self
                .skipped
                .iter()
                .position(|k| k.index == counter)
                .ok_or(SignalError::Duplicate)?;
            return self.skipped.remove(position).ok_or(SignalError::Duplicate);
        }
        if counter - self.chain.index > MAX_FORWARD_JUMP {
            return Err(SignalError::TooFarAhead);
        }
        while self.chain.index < counter {
            self.skipped.push_back(self.chain.message_keys());
            if self.skipped.len() > MAX_FORWARD_JUMP as usize {
                self.skipped.pop_front();
            }
            self.chain = self.chain.next()?;
        }
        let keys = self.chain.message_keys();
        self.chain = self.chain.next()?;
        Ok(keys)
    }
}
