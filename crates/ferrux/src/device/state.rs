//! Estado do dispositivo: identidade, prekeys, sessões Signal, identidades
//! conhecidas e IDs de mensagens já processadas.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use crate::KeyPair;
use crate::signal::{LocalIdentity, PreKeyBundle, SenderKeyRecord, Session, sign_prekey};

/// IDs de prekey ocupam 3 bytes no protocolo.
pub(crate) const MAX_PRE_KEY_ID: u32 = 0x00FF_FFFF;
/// Mensagens lembradas para descartar reentregas.
pub(crate) const MAX_SEEN: usize = 10_000;

/// Prekey assinada atual.
#[derive(Clone)]
pub struct SignedPreKey {
    pub id: u32,
    pub key: KeyPair,
    pub signature: [u8; 64],
}

#[derive(Clone)]
pub struct DeviceState {
    pub(crate) local: LocalIdentity,
    pub(crate) signed_pre_key: SignedPreKey,
    pub(crate) pre_keys: BTreeMap<u32, KeyPair>,
    pub(crate) next_pre_key_id: u32,
    /// Em `Arc`: clonar o estado copia ponteiros, e mudar uma sessão copia só ela.
    pub(crate) sessions: BTreeMap<String, Arc<Session>>,
    pub(crate) identities: BTreeMap<String, [u8; 32]>,
    /// Sender Keys por `grupo|remetente` (`grupo|` para a própria).
    pub(crate) sender_keys: BTreeMap<String, Arc<SenderKeyRecord>>,
    pub(crate) seen: VecDeque<String>,
    /// `ADVSignedDeviceIdentity` recebido no pareamento (`PairSuccess::account`),
    /// enviado em recibos de retentativa como `device-identity`.
    pub(crate) account: Option<Vec<u8>>,
    /// Usuário PN → usuário LID, e o inverso (sempre em par).
    pub(crate) lid_by_pn: BTreeMap<String, String>,
    pub(crate) pn_by_lid: BTreeMap<String, String>,
    /// Nomes por `usuario@servidor`.
    pub(crate) contacts: BTreeMap<String, super::contacts::ContactNames>,
    /// Usuários da própria conta (número e LID), do `pair-success`.
    pub(crate) own_pn: Option<String>,
    pub(crate) own_lid: Option<String>,
}

impl std::fmt::Debug for DeviceState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceState")
            .field("pre_keys", &self.pre_keys.len())
            .field("sessions", &self.sessions.len())
            .field("sender_keys", &self.sender_keys.len())
            .finish_non_exhaustive()
    }
}

impl DeviceState {
    /// Estado novo. `random` são 64 bytes aleatórios para a assinatura XEdDSA.
    pub fn new(
        registration_id: u32,
        identity: KeyPair,
        signed_pre_key: KeyPair,
        random: &[u8; 64],
    ) -> Self {
        let signature = sign_prekey(&identity, signed_pre_key.public(), random);
        Self {
            local: LocalIdentity {
                identity,
                registration_id,
            },
            signed_pre_key: SignedPreKey {
                id: 1,
                key: signed_pre_key,
                signature,
            },
            pre_keys: BTreeMap::new(),
            next_pre_key_id: 1,
            sessions: BTreeMap::new(),
            identities: BTreeMap::new(),
            sender_keys: BTreeMap::new(),
            seen: VecDeque::new(),
            account: None,
            lid_by_pn: BTreeMap::new(),
            pn_by_lid: BTreeMap::new(),
            contacts: BTreeMap::new(),
            own_pn: None,
            own_lid: None,
        }
    }

    pub fn account(&self) -> Option<&[u8]> {
        self.account.as_deref()
    }

    pub fn local(&self) -> &LocalIdentity {
        &self.local
    }

    pub fn signed_pre_key(&self) -> &SignedPreKey {
        &self.signed_pre_key
    }

    /// Acrescenta prekeys de uso único e devolve `(id, chave pública)` para
    /// enviar ao servidor. Os IDs dão a volta em 2^24 - 1, como no whatsmeow.
    pub fn add_pre_keys(
        &mut self,
        keys: impl IntoIterator<Item = KeyPair>,
    ) -> Vec<(u32, [u8; 32])> {
        keys.into_iter()
            .map(|key| {
                let id = self.next_pre_key_id;
                self.next_pre_key_id = if id >= MAX_PRE_KEY_ID { 1 } else { id + 1 };
                let public = *key.public();
                self.pre_keys.insert(id, key);
                (id, public)
            })
            .collect()
    }

    pub fn pre_key_count(&self) -> usize {
        self.pre_keys.len()
    }

    pub fn session(&self, address: &str) -> Option<&Session> {
        self.sessions.get(address).map(Arc::as_ref)
    }

    /// Identidade conhecida de um endereço.
    pub fn identity(&self, address: &str) -> Option<&[u8; 32]> {
        self.identities.get(address)
    }

    /// Pacote de prekeys deste dispositivo, como o servidor o entregaria.
    pub fn bundle(&self, pre_key: Option<u32>) -> PreKeyBundle {
        PreKeyBundle {
            registration_id: self.local.registration_id,
            identity_key: *self.local.identity.public(),
            signed_pre_key_id: self.signed_pre_key.id,
            signed_pre_key: *self.signed_pre_key.key.public(),
            signed_pre_key_signature: self.signed_pre_key.signature,
            pre_key: pre_key.and_then(|id| Some((id, *self.pre_keys.get(&id)?.public()))),
        }
    }

    /// Chave da Sender Key de `sender` no grupo; `sender` vazio = a própria.
    pub(crate) fn sender_key_name(group: &str, sender: &str) -> String {
        format!("{group}|{sender}")
    }

    pub(crate) fn was_seen(&self, key: &str) -> bool {
        self.seen.iter().any(|k| k == key)
    }

    pub(crate) fn mark_seen(&mut self, key: String) {
        if self.seen.len() >= MAX_SEEN {
            self.seen.pop_front();
        }
        self.seen.push_back(key);
    }
}
