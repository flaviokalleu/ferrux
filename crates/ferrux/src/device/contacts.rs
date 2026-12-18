//! Contatos salvos (whatsmeow `store.ContactStore`): nomes da ação `contact`
//! do App State (`PutContactName`) e push names das mensagens (`PutPushName`).

use super::state::DeviceState;
use crate::Jid;
use crate::appstate::{AppAction, Mutation, Operation};

/// Contatos guardados no estado gravado; acima disso, novos são ignorados.
pub(crate) const MAX_CONTACTS: usize = 1 << 16;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContactNames {
    pub first_name: String,
    pub full_name: String,
    pub push_name: String,
}

/// O JID sem o dispositivo (`ToNonAD`).
pub(crate) fn non_ad(jid: &Jid) -> Jid {
    match jid {
        Jid::Device {
            user, domain_type, ..
        } => Jid::Device {
            user: user.clone(),
            domain_type: *domain_type,
            device: 0,
        },
        other => other.clone(),
    }
}

/// `usuario@servidor` sem dispositivo; `None` se não for de usuário.
pub(crate) fn contact_key(jid: &Jid) -> Option<String> {
    match jid {
        Jid::Pair {
            user: Some(user), ..
        }
        | Jid::Device { user, .. }
            if !user.is_empty() =>
        {
            Some(non_ad(jid).to_string())
        }
        _ => None,
    }
}

/// O mesmo para o JID em texto do índice do App State.
fn key_from_text(jid: &str) -> Option<String> {
    let (user, server) = jid.split_once('@')?;
    let user = user.split(':').next()?;
    (!user.is_empty() && !server.is_empty()).then(|| format!("{user}@{server}"))
}

impl DeviceState {
    fn contact_entry(&mut self, key: String) -> Option<&mut ContactNames> {
        if !self.contacts.contains_key(&key) && self.contacts.len() >= MAX_CONTACTS {
            return None;
        }
        Some(self.contacts.entry(key).or_default())
    }

    /// Aplica as mutações `contact`; `true` se algo mudou. Remoção apaga os nomes.
    pub(crate) fn apply_contact_mutations(&mut self, mutations: &[Mutation]) -> bool {
        let mut changed = false;
        for m in mutations {
            let (Some("contact"), Some(jid)) =
                (m.index.first().map(String::as_str), m.index.get(1))
            else {
                continue;
            };
            let (first, full) = match (&m.operation, &m.action) {
                (Operation::Remove, _) => (None, None),
                (
                    Operation::Set,
                    AppAction::Contact {
                        first_name,
                        full_name,
                    },
                ) => (first_name.clone(), full_name.clone()),
                _ => continue,
            };
            let Some(entry) = key_from_text(jid).and_then(|k| self.contact_entry(k)) else {
                continue;
            };
            let next = ContactNames {
                first_name: first.unwrap_or_default(),
                full_name: full.unwrap_or_default(),
                ..entry.clone()
            };
            changed |= *entry != next;
            *entry = next;
        }
        changed
    }

    /// Grava o push name; `true` se mudou. Vazio e `-` são ignorados, como no whatsmeow.
    pub(crate) fn put_push_name(&mut self, jid: &Jid, name: &str) -> bool {
        if name.is_empty() || name == "-" {
            return false;
        }
        let Some(entry) = contact_key(jid).and_then(|k| self.contact_entry(k)) else {
            return false;
        };
        let changed = entry.push_name != name;
        entry.push_name = name.to_owned();
        changed
    }

    pub fn contact(&self, jid: &Jid) -> Option<&ContactNames> {
        self.contacts.get(&contact_key(jid)?)
    }

    /// Contatos com nome completo: os que recebem status (`getStatusBroadcastRecipients`).
    pub fn saved_contacts(&self) -> Vec<Jid> {
        self.contacts
            .iter()
            .filter(|(_, names)| !names.full_name.is_empty())
            .filter_map(|(key, _)| {
                let (user, server) = key.split_once('@')?;
                Some(Jid::Pair {
                    user: Some(user.to_owned()),
                    server: server.to_owned(),
                })
            })
            .collect()
    }
}
