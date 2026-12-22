//! Processamento de mensagens 1:1 recebidas: decifra, remove o padding, lê o
//! conteúdo e devolve o estado novo sem alterar o atual. Reentregas já
//! processadas são descartadas.

use super::state::DeviceState;
use crate::message::{
    EncKind, EncPayload, IncomingMessage, MessageContent, parse_sender_key_distribution, unpad,
    unwrap_device_sent,
};
use crate::signal::{SenderKeyDistribution, SignalError};
use crate::{AttrValue, KeyPair};
use std::sync::Arc;

/// Motivo de uma mensagem não decifrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum UndecryptableReason {
    Signal(SignalError),
    BadPadding,
    /// Sem `enc` ou tipo ainda não tratado.
    Unsupported,
    /// `skmsg` de um remetente cuja Sender Key não temos (whatsmeow `ErrNoSenderKeyForUser`).
    NoSenderKey,
}

/// Evento entregue ao consumidor.
#[derive(Clone, PartialEq)]
#[non_exhaustive]
pub enum Event {
    Message {
        id: String,
        /// Conversa: o grupo ou o remetente.
        chat: String,
        /// Endereço do dispositivo remetente.
        sender: String,
        timestamp: Option<u64>,
        /// Destino, quando enviada por outro dispositivo da própria conta.
        sent_to: Option<String>,
        content: MessageContent,
    },
    /// Não foi decifrada; o estado não mudou e a reentrega será tentada de novo.
    Undecryptable {
        id: String,
        sender: String,
        reason: UndecryptableReason,
    },
    /// A identidade do remetente mudou (reinstalação ou novo aparelho).
    IdentityChanged { sender: String },
    /// O push name de um contato mudou (whatsmeow `events.PushName`); `old`
    /// vazio na primeira vez. Sai depois de o nome novo estar gravado.
    PushNameChanged {
        jid: crate::Jid,
        alt: Option<crate::Jid>,
        old: String,
        new: String,
    },
}

impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Message { id, content, .. } => write!(f, "Message({id}, {content:?})"),
            Self::Undecryptable { id, reason, .. } => write!(f, "Undecryptable({id}, {reason:?})"),
            Self::IdentityChanged { .. } => f.write_str("IdentityChanged(..)"),
            // Nomes são dados pessoais: fora do `Debug`.
            Self::PushNameChanged { .. } => f.write_str("PushNameChanged(..)"),
        }
    }
}

/// Resultado do processamento.
#[derive(Debug)]
pub enum Received {
    /// Já processada antes: nada a fazer além do recibo.
    Duplicate,
    /// `state` é `None` quando nada mudou.
    Processed {
        state: Option<Box<DeviceState>>,
        events: Vec<Event>,
    },
}

/// Endereço do remetente: `participant` em grupos, senão `from`.
pub(crate) fn sender_address(message: &IncomingMessage) -> String {
    attr_text(message.participant.as_ref().unwrap_or(&message.from))
}

fn attr_text(value: &AttrValue) -> String {
    match value {
        AttrValue::Jid(jid) => jid.to_string(),
        AttrValue::Text(text) => text.clone(),
    }
}

/// Decifra o `enc` 1:1 (`pkmsg` ou `msg`) em `next` e remove o padding.
fn decrypt_pairwise(
    state: &DeviceState,
    next: &mut DeviceState,
    sender: &str,
    enc: &EncPayload,
    new_ratchet: &mut dyn FnMut() -> KeyPair,
    events: &mut Vec<Event>,
) -> Result<Vec<u8>, UndecryptableReason> {
    let session = Arc::make_mut(next.sessions.entry(sender.to_owned()).or_default());
    let mut sender_identity = None;
    let (plaintext, used_pre_key) = match enc.kind {
        EncKind::PreKey => session
            .decrypt_prekey_message(
                &enc.ciphertext,
                &state.local,
                |id| (id == state.signed_pre_key.id).then(|| state.signed_pre_key.key.clone()),
                |id| state.pre_keys.get(&id).cloned(),
                |identity| {
                    sender_identity = Some(*identity);
                    true
                },
                new_ratchet,
            )
            .map(|d| (d.plaintext, d.used_pre_key)),
        _ => session
            .decrypt_message(&enc.ciphertext, new_ratchet)
            .map(|p| (p, None)),
    }
    .map_err(UndecryptableReason::Signal)?;
    let body = unpad(&plaintext, enc.version)
        .map_err(|_| UndecryptableReason::BadPadding)?
        .to_vec();
    if let Some(id) = used_pre_key {
        next.pre_keys.remove(&id);
    }
    if let Some(identity) = sender_identity
        && next
            .identities
            .insert(sender.to_owned(), identity)
            .is_some_and(|old| old != identity)
    {
        events.push(Event::IdentityChanged {
            sender: sender.to_owned(),
        });
    }
    Ok(body)
}

/// Guarda a Sender Key de `sender` se `body` trouxer uma distribuição.
fn process_distribution(
    next: &mut DeviceState,
    sender: &str,
    body: &[u8],
) -> Result<bool, UndecryptableReason> {
    let Some((group, bytes)) = parse_sender_key_distribution(body) else {
        return Ok(false);
    };
    let distribution = SenderKeyDistribution::parse(&bytes).map_err(UndecryptableReason::Signal)?;
    Arc::make_mut(
        next.sender_keys
            .entry(DeviceState::sender_key_name(&group, sender))
            .or_default(),
    )
    .process(&distribution);
    Ok(true)
}

pub fn receive(
    state: &DeviceState,
    message: &IncomingMessage,
    new_ratchet: &mut dyn FnMut() -> KeyPair,
) -> Received {
    let sender = sender_address(message);
    let chat = attr_text(&message.from);
    let seen_key = format!("{sender}|{}", message.id);
    if state.was_seen(&seen_key) {
        return Received::Duplicate;
    }
    let undecryptable = |reason| Received::Processed {
        state: None,
        events: vec![Event::Undecryptable {
            id: message.id.clone(),
            sender: sender.clone(),
            reason,
        }],
    };

    let mut next = state.clone();
    // Decifra pelo LID quando o remetente veio pelo número e o LID é conhecido.
    let crypto = match message.participant.as_ref().unwrap_or(&message.from) {
        AttrValue::Jid(jid) => next.lid_crypto_address(jid, message.sender_alt.as_ref()),
        AttrValue::Text(_) => None,
    }
    .unwrap_or_else(|| sender.clone());
    let mut events = Vec::new();
    let mut body = None;
    let mut only_distribution = false;
    if let Some(enc) = message
        .encrypted
        .iter()
        .find(|e| e.kind != EncKind::SenderKey)
    {
        match decrypt_pairwise(state, &mut next, &crypto, enc, new_ratchet, &mut events)
            .and_then(|b| process_distribution(&mut next, &crypto, &b).map(|has| (b, has)))
        {
            Ok((b, has_distribution)) => {
                only_distribution = has_distribution
                    && MessageContent::decode(&b) == Some(MessageContent::Unsupported);
                body = Some(b);
            }
            Err(reason) => return undecryptable(reason),
        }
    }
    if let Some(enc) = message
        .encrypted
        .iter()
        .find(|e| e.kind == EncKind::SenderKey)
    {
        let Some(record) = next
            .sender_keys
            .get_mut(&DeviceState::sender_key_name(&chat, &crypto))
            .map(Arc::make_mut)
        else {
            return undecryptable(UndecryptableReason::NoSenderKey);
        };
        let plaintext = match record.decrypt(&enc.ciphertext) {
            Ok(p) => p,
            Err(err) => return undecryptable(UndecryptableReason::Signal(err)),
        };
        match unpad(&plaintext, enc.version) {
            Ok(b) => body = Some(b.to_vec()),
            Err(_) => return undecryptable(UndecryptableReason::BadPadding),
        }
        only_distribution = false;
    }
    let Some(body) = body else {
        return undecryptable(UndecryptableReason::Unsupported);
    };

    if !only_distribution {
        let (sent_to, content) = match unwrap_device_sent(&body) {
            Some((destination, inner)) => (Some(destination), MessageContent::decode(&inner)),
            None => (None, MessageContent::decode(&body)),
        };
        events.push(Event::Message {
            id: message.id.clone(),
            chat,
            sender,
            timestamp: message.timestamp,
            sent_to,
            content: content.unwrap_or(MessageContent::Unsupported),
        });
    }
    next.mark_seen(seen_key);
    Received::Processed {
        state: Some(Box::new(next)),
        events,
    }
}
