//! Mapa 1:1 entre número (PN, `s.whatsapp.net`) e LID (`lid`), como o
//! `CachedLIDMap` do whatsmeow: gravar um par apaga o LID antigo do número
//! e troca o número antigo do LID.

use std::collections::BTreeMap;

use super::state::DeviceState;
use crate::Jid;

/// Pares guardados no estado gravado; acima disso, pares novos são ignorados.
pub(crate) const MAX_LID_MAPPINGS: usize = 1 << 16;

/// Usuário de um JID `user@server` (ou de dispositivo) no servidor dado.
pub(super) fn user_on<'a>(jid: &'a Jid, server: &str) -> Option<&'a str> {
    match jid {
        Jid::Pair {
            user: Some(user),
            server: s,
        } if s == server && !user.is_empty() => Some(user),
        // JID de dispositivo: domínio 0 = número, 1 = LID.
        Jid::Device {
            user, domain_type, ..
        } if !user.is_empty()
            && ((*domain_type == 0x00 && server == "s.whatsapp.net")
                || (*domain_type == 0x01 && server == "lid")) =>
        {
            Some(user)
        }
        _ => None,
    }
}

/// `numero[:dispositivo]@s.whatsapp.net` → `lid[:dispositivo]@lid`, se `address` é do número.
fn rename_address(address: &str, pn: &str, lid: &str) -> Option<String> {
    let rest = address.strip_prefix(pn)?.strip_suffix("@s.whatsapp.net")?;
    (rest.is_empty()
        || rest
            .strip_prefix(':')
            .is_some_and(|d| d.parse::<u8>().is_ok()))
    .then(|| format!("{lid}{rest}@lid"))
}

/// Move as entradas do número para o LID; a migrada vence em conflito, como
/// o `ON CONFLICT DO UPDATE` do whatsmeow.
fn migrate_keys<V>(map: &mut BTreeMap<String, V>, rename: impl Fn(&str) -> Option<String>) -> bool {
    let moved: Vec<(String, String)> = map
        .keys()
        .filter_map(|k| Some((k.clone(), rename(k)?)))
        .collect();
    for (old, new) in &moved {
        if let Some(value) = map.remove(old) {
            map.insert(new.clone(), value);
        }
    }
    !moved.is_empty()
}

fn has_prefixed<V>(
    map: &BTreeMap<String, V>,
    prefix: &str,
    rename: impl Fn(&str) -> Option<String>,
) -> bool {
    map.range(prefix.to_owned()..)
        .take_while(|(k, _)| k.starts_with(prefix))
        .any(|(k, _)| rename(k).is_some())
}

impl DeviceState {
    /// Endereço de criptografia do remetente: o LID quando o remetente vem
    /// pelo número e o LID é conhecido (`alt` ou o mapa). Nesse caso, sessões,
    /// identidades e Sender Keys do número passam para o LID (whatsmeow
    /// `migrateSessionStore` / `MigratePNToLID`).
    pub(crate) fn lid_crypto_address(&mut self, sender: &Jid, alt: Option<&Jid>) -> Option<String> {
        let pn = user_on(sender, "s.whatsapp.net")?.to_owned();
        let lid = match alt.and_then(|a| user_on(a, "lid")) {
            Some(lid) => lid.to_owned(),
            None => self.lid_by_pn.get(&pn)?.clone(),
        };
        let rename = |k: &str| rename_address(k, &pn, &lid);
        // Chaves do número ficam juntas na ordem: só esse trecho é lido.
        if has_prefixed(&self.sessions, &pn, rename) || has_prefixed(&self.identities, &pn, rename)
        {
            migrate_keys(&mut self.sessions, rename);
            migrate_keys(&mut self.identities, rename);
            migrate_keys(&mut self.sender_keys, |k| {
                let (group, address) = k.rsplit_once('|')?;
                Some(format!("{group}|{}", rename(address)?))
            });
        }
        let device = match sender {
            Jid::Device { device, .. } if *device != 0 => format!(":{device}"),
            _ => String::new(),
        };
        Some(format!("{lid}{device}@lid"))
    }

    /// Grava o par; `false` se não mudou nada ou se o par é inválido.
    pub(crate) fn put_lid_mapping(&mut self, lid: &Jid, pn: &Jid) -> bool {
        let (Some(lid), Some(pn)) = (user_on(lid, "lid"), user_on(pn, "s.whatsapp.net")) else {
            return false;
        };
        if self.lid_by_pn.get(pn).is_some_and(|l| l == lid) {
            return false;
        }
        let new_entry = !self.lid_by_pn.contains_key(pn) && !self.pn_by_lid.contains_key(lid);
        if new_entry && self.lid_by_pn.len() >= MAX_LID_MAPPINGS {
            return false;
        }
        if let Some(old_lid) = self.lid_by_pn.remove(pn) {
            self.pn_by_lid.remove(&old_lid);
        }
        if let Some(old_pn) = self.pn_by_lid.remove(lid) {
            self.lid_by_pn.remove(&old_pn);
        }
        self.lid_by_pn.insert(pn.to_owned(), lid.to_owned());
        self.pn_by_lid.insert(lid.to_owned(), pn.to_owned());
        true
    }

    /// `true` se `(a, b)`, em qualquer ordem, é um par válido ainda não gravado.
    pub(crate) fn is_new_lid_pair(&self, a: &Jid, b: &Jid) -> bool {
        let pair = match (user_on(a, "lid"), user_on(b, "s.whatsapp.net")) {
            (Some(lid), Some(pn)) => Some((lid, pn)),
            _ => user_on(b, "lid").zip(user_on(a, "s.whatsapp.net")),
        };
        pair.is_some_and(|(lid, pn)| self.lid_by_pn.get(pn).is_none_or(|known| known != lid))
    }

    pub fn lid_for_pn(&self, pn: &Jid) -> Option<Jid> {
        let lid = self.lid_by_pn.get(user_on(pn, "s.whatsapp.net")?)?;
        Some(Jid::Pair {
            user: Some(lid.clone()),
            server: "lid".into(),
        })
    }

    pub fn pn_for_lid(&self, lid: &Jid) -> Option<Jid> {
        let pn = self.pn_by_lid.get(user_on(lid, "lid")?)?;
        Some(Jid::Pair {
            user: Some(pn.clone()),
            server: "s.whatsapp.net".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::rename_address;

    #[test]
    fn renomeia_so_o_numero_exato() {
        assert_eq!(
            rename_address("551190@s.whatsapp.net", "551190", "9").as_deref(),
            Some("9@lid")
        );
        assert_eq!(
            rename_address("551190:3@s.whatsapp.net", "551190", "9").as_deref(),
            Some("9:3@lid")
        );
        assert_eq!(
            rename_address("5511901@s.whatsapp.net", "551190", "9"),
            None,
            "outro número com o mesmo prefixo"
        );
        assert_eq!(
            rename_address("551190:x@s.whatsapp.net", "551190", "9"),
            None
        );
        assert_eq!(rename_address("551190@lid", "551190", "9"), None);
    }
}
