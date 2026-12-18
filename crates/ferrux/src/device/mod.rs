//! Dispositivo com estado persistente: cada mudança é gravada no
//! `EncryptedStore` antes de valer na memória e antes de gerar eventos.

mod inbox;
mod persist;
mod state;

pub use inbox::{Event, Received, UndecryptableReason, receive};
pub use state::{DeviceState, SignedPreKey};

use crate::message::{
    EncKind, MessageContent, enc_node, pad, parse_incoming, sender_key_distribution_message,
};
use crate::signal::{PreKeyBundle, SenderKeyRecord, SignalError};
use crate::store::{EncryptedStore, StoreError};
use crate::{KeyPair, Node};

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
        }
    }
}

impl std::error::Error for DeviceError {}

impl From<StoreError> for DeviceError {
    fn from(err: StoreError) -> Self {
        Self::Store(err)
    }
}

pub struct Device {
    state: DeviceState,
    store: EncryptedStore,
}

impl std::fmt::Debug for Device {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Device")
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl Device {
    /// Abre o estado gravado ou grava o criado por `create`.
    pub fn open(
        store: EncryptedStore,
        create: impl FnOnce() -> DeviceState,
    ) -> Result<Self, DeviceError> {
        let state = match store.load()? {
            Some(bytes) => DeviceState::from_bytes(&bytes).map_err(DeviceError::Corrupt)?,
            None => {
                let state = create();
                store.save(&state.to_bytes())?;
                state
            }
        };
        Ok(Self { state, store })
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

    /// Processa um nó `message`. Os eventos só saem depois de o estado novo
    /// estar gravado; se a gravação falhar, nada muda e a reentrega funciona.
    pub fn handle_message(&mut self, node: &Node) -> Result<Vec<Event>, DeviceError> {
        let message = parse_incoming(node).ok_or(DeviceError::NotAMessage)?;
        match receive(&self.state, &message, &mut KeyPair::generate) {
            Received::Duplicate => Ok(Vec::new()),
            Received::Processed { state, events } => {
                if let Some(next) = state {
                    self.commit(*next)?;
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
        let own = DeviceState::sender_key_name(group, "");
        if !next.sender_keys.contains_key(&own) {
            let mut key_id = [0u8; 4];
            let mut chain_key = [0u8; 32];
            getrandom::fill(&mut key_id).map_err(|_| DeviceError::Random)?;
            getrandom::fill(&mut chain_key).map_err(|_| DeviceError::Random)?;
            let key_id = u32::from_be_bytes(key_id) & 0x7FFF_FFFF;
            next.sender_keys.insert(
                own.clone(),
                SenderKeyRecord::create_own(key_id, chain_key, KeyPair::generate()),
            );
        }
        let record = next.sender_keys.get_mut(&own).expect("inserida acima");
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
    let session = next.sessions.entry(address.to_owned()).or_default();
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
