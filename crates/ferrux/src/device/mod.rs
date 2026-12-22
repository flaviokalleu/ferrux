//! Dispositivo com estado persistente: cada mudança é gravada no
//! `EncryptedStore` antes de valer na memória e antes de gerar eventos.

mod contacts;
mod inbox;
mod lid;
mod persist;
mod phone;
mod resend;
mod state;

pub use contacts::ContactNames;
pub use inbox::{Event, Received, UndecryptableReason, receive};
pub use state::{DeviceState, SignedPreKey};

use crate::appstate::Mutation;
use crate::message::{
    EncKind, MessageContent, RetryKeys, enc_node, pad, parse_incoming,
    sender_key_distribution_message,
};
use crate::signal::{PreKeyBundle, SenderKeyRecord, SignalError};
use crate::store::{EncryptedStore, StateStore, StoreError};
use crate::{AttrValue, Jid, KeyPair, Node};
use std::sync::Arc;

#[derive(Debug)]
#[non_exhaustive]
pub enum DeviceError {
    Store(StoreError),
    /// Estado gravado ilegível.
    Corrupt(SignalError),
    Signal(SignalError),
    NotAMessage,
    /// Não há sessão e nenhum pacote de prekeys foi dado.
    NoSession,
    Random,
    /// Recibo de retentativa com `keys` inválidas.
    InvalidRetry,
}

impl std::fmt::Display for DeviceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Store(err) => write!(f, "falha no armazenamento: {err}"),
            Self::Corrupt(err) => write!(f, "estado gravado inválido: {err}"),
            Self::Signal(err) => write!(f, "falha no Signal: {err}"),
            Self::NotAMessage => f.write_str("o nó não é uma mensagem"),
            Self::NoSession => f.write_str("sem sessão com o destinatário"),
            Self::Random => f.write_str("falha no gerador aleatório"),
            Self::InvalidRetry => {
                f.write_str("pacote de prekeys inválido no recibo de retentativa")
            }
        }
    }
}

impl std::error::Error for DeviceError {}

impl From<StoreError> for DeviceError {
    fn from(err: StoreError) -> Self {
        Self::Store(err)
    }
}

pub struct Device<S: StateStore = EncryptedStore> {
    state: DeviceState,
    store: S,
    recent: resend::Recent,
}

impl<S: StateStore> std::fmt::Debug for Device<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Device")
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl<S: StateStore> Device<S> {
    /// Abre o estado gravado ou grava o criado por `create`.
    pub fn open(store: S, create: impl FnOnce() -> DeviceState) -> Result<Self, DeviceError> {
        let state = match store.load()? {
            Some(bytes) => DeviceState::from_bytes(&bytes).map_err(DeviceError::Corrupt)?,
            None => {
                let state = create();
                store.save(&state.to_bytes())?;
                state
            }
        };
        Ok(Self {
            state,
            store,
            recent: resend::Recent::default(),
        })
    }

    pub fn state(&self) -> &DeviceState {
        &self.state
    }

    fn commit(&mut self, next: DeviceState) -> Result<(), DeviceError> {
        self.store.save(&next.to_bytes())?;
        self.state = next;
        Ok(())
    }

    /// Gera e grava novas prekeys; devolve as públicas para enviar ao servidor.
    pub fn add_pre_keys(&mut self, count: usize) -> Result<Vec<(u32, [u8; 32])>, DeviceError> {
        let mut next = self.state.clone();
        let public = next.add_pre_keys((0..count).map(|_| KeyPair::generate()));
        self.commit(next)?;
        Ok(public)
    }

    /// Aplica as mutações `contact` de um patch do App State já decifrado
    /// (`appstate::decode_patch`); uma gravação só, e nenhuma se nada mudou.
    pub fn apply_contacts(&mut self, mutations: &[Mutation]) -> Result<(), DeviceError> {
        let mut next = self.state.clone();
        if next.apply_contact_mutations(mutations) {
            self.commit(next)?;
        }
        Ok(())
    }

    /// Grava pares `(LID, PN)` vistos em respostas do servidor; uma gravação
    /// só, e nenhuma se nada mudou.
    pub fn put_lid_mappings<'a>(
        &mut self,
        pairs: impl IntoIterator<Item = (&'a Jid, &'a Jid)>,
    ) -> Result<(), DeviceError> {
        let mut next = self.state.clone();
        let mut changed = false;
        for (lid, pn) in pairs {
            changed |= next.put_lid_mapping(lid, pn);
        }
        if changed {
            self.commit(next)?;
        }
        Ok(())
    }

    /// Guarda a identidade da conta recebida no pareamento.
    pub fn set_account(&mut self, account: Vec<u8>) -> Result<(), DeviceError> {
        let mut next = self.state.clone();
        next.account = Some(account);
        self.commit(next)
    }

    /// Chaves para um recibo de retentativa: gera e grava uma prekey nova,
    /// como `GenOnePreKey`. `None` se a conta ainda não foi guardada.
    pub fn retry_keys(&mut self) -> Result<Option<RetryKeys>, DeviceError> {
        let Some(account) = self.state.account.clone() else {
            return Ok(None);
        };
        let pre_key = self.add_pre_keys(1)?.remove(0);
        let signed = &self.state.signed_pre_key;
        Ok(Some(RetryKeys {
            identity: *self.state.local.identity.public(),
            pre_key,
            signed_pre_key: (signed.id, *signed.key.public(), signed.signature),
            device_identity: account,
        }))
    }

    /// Processa um nó `message`. Os eventos só saem depois de o estado novo
    /// estar gravado; se a gravação falhar, nada muda e a reentrega funciona.
    pub fn handle_message(&mut self, node: &Node) -> Result<Vec<Event>, DeviceError> {
        let message = parse_incoming(node).ok_or(DeviceError::NotAMessage)?;
        match receive(&self.state, &message, &mut KeyPair::generate) {
            Received::Duplicate => Ok(Vec::new()),
            Received::Processed { state, mut events } => {
                let mut next = state.map(|next| *next);
                // Par número↔LID do remetente (whatsmeow `StoreLIDPNMapping`), na mesma gravação.
                let sender = match message.participant.as_ref().unwrap_or(&message.from) {
                    AttrValue::Jid(jid) => Some(jid),
                    AttrValue::Text(_) => None,
                };
                // Só o aparelho principal da conta responde a pedidos de reenvio (whatsmeow `handleProtocolMessage`).
                if !sender.is_some_and(|s| self.is_own_primary(s)) {
                    for event in &mut events {
                        if let Event::Message {
                            content: c @ MessageContent::UnavailableResponse { .. },
                            ..
                        } = event
                        {
                            *c = MessageContent::Unsupported;
                        }
                    }
                }
                if let (Some(sender), Some(alt)) = (sender, &message.sender_alt)
                    && next
                        .as_ref()
                        .unwrap_or(&self.state)
                        .is_new_lid_pair(sender, alt)
                {
                    let target = next.get_or_insert_with(|| self.state.clone());
                    if !target.put_lid_mapping(sender, alt) {
                        target.put_lid_mapping(alt, sender);
                    }
                }
                // Push name do remetente (whatsmeow `updatePushName`), também no endereço alternativo.
                if let (Some(sender), Some(AttrValue::Text(name))) = (sender, node.attr("notify"))
                    && !name.is_empty()
                    && name != "-"
                    && next
                        .as_ref()
                        .unwrap_or(&self.state)
                        .contact(sender)
                        .is_none_or(|c| c.push_name != *name)
                {
                    let target = next.get_or_insert_with(|| self.state.clone());
                    let old = target
                        .contact(sender)
                        .map(|c| c.push_name.clone())
                        .unwrap_or_default();
                    target.put_push_name(sender, name);
                    if let Some(alt) = &message.sender_alt {
                        target.put_push_name(alt, name);
                    }
                    events.push(Event::PushNameChanged {
                        jid: contacts::non_ad(sender),
                        alt: message.sender_alt.as_ref().map(contacts::non_ad),
                        old,
                        new: name.clone(),
                    });
                }
                if let Some(next) = next {
                    self.commit(next)?;
                }
                Ok(events)
            }
        }
    }

    /// Cifra `content` para `address` e devolve o nó `enc`. Sem sessão, usa
    /// `bundle` para criar uma. A sessão avançada é gravada antes do retorno.
    pub fn encrypt_for(
        &mut self,
        address: &str,
        bundle: Option<&PreKeyBundle>,
        content: &MessageContent,
    ) -> Result<(EncKind, Node), DeviceError> {
        let mut next = self.state.clone();
        let result = encrypt_pairwise(&mut next, address, bundle, &content.encode())?;
        self.commit(next)?;
        Ok(result)
    }

    /// Cifra `content` para um grupo: a distribuição da Sender Key própria vai
    /// a cada dispositivo de `recipients` pela sessão 1:1, e o conteúdo vai
    /// uma vez em `skmsg` (whatsmeow `sendGroup`).
    ///
    /// shortcut: a distribuição vai sempre a todos; o whatsmeow só a envia a
    /// quem ainda não a tem. Guardar a lista por grupo quando o tamanho importar.
    pub fn encrypt_for_group(
        &mut self,
        group: &str,
        recipients: &[(String, Option<PreKeyBundle>)],
        content: &MessageContent,
    ) -> Result<GroupEncrypted, DeviceError> {
        let mut next = self.state.clone();
        let record = own_sender_key(&mut next, group)?;
        let distribution = record
            .distribution()
            .ok_or(DeviceError::Signal(SignalError::NoSession))?;
        let mut signature_random = [0u8; 64];
        getrandom::fill(&mut signature_random).map_err(|_| DeviceError::Random)?;
        let sender_key_message = record
            .encrypt(&pad(&content.encode(), random_byte()?), &signature_random)
            .map_err(DeviceError::Signal)?;

        let skdm = sender_key_distribution_message(group, &distribution.encode());
        let mut per_device = Vec::with_capacity(recipients.len());
        for (address, bundle) in recipients {
            let (kind, node) = encrypt_pairwise(&mut next, address, bundle.as_ref(), &skdm)?;
            per_device.push((address.clone(), kind, node));
        }
        self.commit(next)?;
        Ok(GroupEncrypted {
            per_device,
            sender_key_message,
        })
    }
}

/// Sender Key própria do grupo, criada na primeira vez (whatsmeow `GroupSessionBuilder.Create`).
fn own_sender_key<'a>(
    next: &'a mut DeviceState,
    group: &str,
) -> Result<&'a mut SenderKeyRecord, DeviceError> {
    let own = DeviceState::sender_key_name(group, "");
    if !next.sender_keys.contains_key(&own) {
        let mut key_id = [0u8; 4];
        let mut chain_key = [0u8; 32];
        getrandom::fill(&mut key_id).map_err(|_| DeviceError::Random)?;
        getrandom::fill(&mut chain_key).map_err(|_| DeviceError::Random)?;
        let key_id = u32::from_be_bytes(key_id) & 0x7FFF_FFFF;
        next.sender_keys.insert(
            own.clone(),
            Arc::new(SenderKeyRecord::create_own(
                key_id,
                chain_key,
                KeyPair::generate(),
            )),
        );
    }
    Ok(Arc::make_mut(
        next.sender_keys.get_mut(&own).expect("inserida acima"),
    ))
}

/// Resultado de `Device::encrypt_for_group`.
pub struct GroupEncrypted {
    /// `(endereço, tipo, nó enc)` com a distribuição da Sender Key.
    pub per_device: Vec<(String, EncKind, Node)>,
    /// Conteúdo para o `enc type="skmsg"`.
    pub sender_key_message: Vec<u8>,
}

impl std::fmt::Debug for GroupEncrypted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GroupEncrypted")
            .field("devices", &self.per_device.len())
            .finish_non_exhaustive()
    }
}

fn random_byte() -> Result<u8, DeviceError> {
    let mut random = [0u8; 1];
    getrandom::fill(&mut random).map_err(|_| DeviceError::Random)?;
    Ok(random[0])
}

/// Cifra `plaintext` (já serializado, sem padding) na sessão com `address`.
fn encrypt_pairwise(
    next: &mut DeviceState,
    address: &str,
    bundle: Option<&PreKeyBundle>,
    plaintext: &[u8],
) -> Result<(EncKind, Node), DeviceError> {
    let padded = pad(plaintext, random_byte()?);
    let local = next.local.clone();
    let session = Arc::make_mut(next.sessions.entry(address.to_owned()).or_default());
    if !session.has_session() {
        let bundle = bundle.ok_or(DeviceError::NoSession)?;
        session
            .initiate(&local, bundle, KeyPair::generate(), KeyPair::generate())
            .map_err(DeviceError::Signal)?;
        next.identities
            .insert(address.to_owned(), bundle.identity_key);
    }
    let encrypted = session.encrypt(&padded).map_err(DeviceError::Signal)?;
    let kind = match encrypted.enc_type() {
        "pkmsg" => EncKind::PreKey,
        _ => EncKind::Whisper,
    };
    Ok((kind, enc_node(&encrypted)))
}
