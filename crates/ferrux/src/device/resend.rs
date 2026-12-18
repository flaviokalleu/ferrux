//! Reenvio ao receber um recibo de retentativa (whatsmeow `retry.go`
//! `addRecentMessage` e `handleRetryReceipt`).

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use super::{Device, DeviceError, encrypt_pairwise};
use crate::message::{
    EncKind, MessageContent, parse_prekey_bundle, sender_key_distribution_message, wrap_device_sent,
};
use crate::signal::PreKeyBundle;
use crate::store::StateStore;
use crate::{AttrValue, Content, Jid, Node};

/// Mensagens enviadas guardadas para reenvio (whatsmeow `recentMessagesSize`).
const RECENT_MESSAGES: usize = 256;
/// Pedidos do mesmo remetente para a mesma mensagem a partir dos quais ignoramos.
const MAX_INCOMING_RETRIES: u32 = 10;
/// Intervalo mínimo entre recriações da mesma sessão (whatsmeow `recreateSessionTimeout`).
const RECREATE_SESSION_AFTER: Duration = Duration::from_secs(60 * 60);
/// Contadores guardados; acima disso, a tabela recomeça.
const MAX_TRACKED_COUNTERS: usize = 1024;

/// Memória dos envios recentes. Não é gravada: some ao reiniciar, como no whatsmeow.
#[derive(Default)]
pub(crate) struct Recent {
    order: VecDeque<(String, String)>,
    messages: HashMap<(String, String), MessageContent>,
    counters: HashMap<(String, String), u32>,
    /// Última vez que a sessão com o remetente foi recriada.
    recreated: HashMap<String, Instant>,
}

/// `user@server` sem dispositivo, como `ToNonAD`.
fn chat_of(jid: &Jid) -> String {
    super::contacts::non_ad(jid).to_string()
}

fn text_attr<'a>(node: &'a Node, key: &str) -> Option<&'a str> {
    match node.attr(key)? {
        AttrValue::Text(text) => Some(text),
        AttrValue::Jid(_) => None,
    }
}

impl<S: StateStore> Device<S> {
    /// Guarda uma mensagem enviada para atender um pedido de reenvio.
    pub fn remember_sent(&mut self, to: &Jid, id: &str, content: MessageContent) {
        let key = (chat_of(to), id.to_owned());
        if self.recent.messages.insert(key.clone(), content).is_none() {
            self.recent.order.push_back(key);
        }
        if self.recent.order.len() > RECENT_MESSAGES
            && let Some(old) = self.recent.order.pop_front()
        {
            self.recent.messages.remove(&old);
        }
    }

    /// Monta o reenvio pedido por um `<receipt type="retry">`. `None` quando o
    /// recibo não se aplica: malformado, mensagem desconhecida ou limite de 10
    /// pedidos atingido. Em grupo, a mensagem leva a distribuição da Sender Key
    /// própria; para os próprios aparelhos, vai embrulhada em `deviceSentMessage`.
    /// Devolve [`DeviceError::NoSession`] quando é preciso buscar as prekeys do
    /// remetente: recibo sem `keys` e sem sessão, ou a partir da 2ª tentativa se
    /// a sessão não foi recriada na última hora. Quem chama busca o pacote e
    /// chama [`Self::resend_with_bundle`].
    pub fn resend_for_retry(&mut self, receipt: &Node) -> Result<Option<Node>, DeviceError> {
        self.resend_with_bundle(receipt, None)
    }

    /// Como [`Self::resend_for_retry`], com o pacote de prekeys buscado no servidor
    /// quando o recibo veio sem `keys` (whatsmeow `fetchPreKeys` em `handleRetryReceipt`).
    pub fn resend_with_bundle(
        &mut self,
        receipt: &Node,
        fetched: Option<&PreKeyBundle>,
    ) -> Result<Option<Node>, DeviceError> {
        if receipt.tag != "receipt" || text_attr(receipt, "type") != Some("retry") {
            return Ok(None);
        }
        let Some(AttrValue::Jid(from)) = receipt.attr("from") else {
            return Ok(None);
        };
        // Grupo: `from` é o grupo e `participant` o aparelho que pede. Envio
        // próprio: `recipient` é a conversa (whatsmeow `parseReceipt`).
        let jid_attr = |key| match receipt.attr(key) {
            Some(AttrValue::Jid(jid)) => Some(jid),
            _ => None,
        };
        let is_group = matches!(from, Jid::Pair { server, .. } if server == "g.us");
        let sender = jid_attr("participant").unwrap_or(from);
        let recipient = jid_attr("recipient");
        let chat = recipient.unwrap_or(from);
        let Some(retry) = (match &receipt.content {
            Content::Nodes(children) => children.iter().find(|c| c.tag == "retry"),
            _ => None,
        }) else {
            return Ok(None);
        };
        let (Some(id), Some(t), Some(count)) = (
            text_attr(retry, "id"),
            text_attr(retry, "t"),
            text_attr(retry, "count").and_then(|c| c.parse::<u32>().ok()),
        ) else {
            return Ok(None);
        };

        // A mensagem pode ter sido guardada pelo número e o pedido vir do LID, ou o contrário.
        let alternate = self
            .state
            .pn_for_lid(chat)
            .or_else(|| self.state.lid_for_pn(chat));
        let Some(content) = [Some(chat.clone()), alternate]
            .into_iter()
            .flatten()
            .find_map(|jid| self.recent.messages.get(&(chat_of(&jid), id.to_owned())))
            .cloned()
        else {
            return Ok(None);
        };

        let bundle = match receipt_has_keys(receipt) {
            true => Some(parse_prekey_bundle(receipt).map_err(|_| DeviceError::InvalidRetry)?),
            false => fetched.cloned(),
        };
        let mut next = self.state.clone();
        let address = next
            .lid_crypto_address(sender, None)
            .unwrap_or_else(|| sender.to_string());
        // Sem pacote, decide se precisa buscar prekeys (whatsmeow `shouldRecreateSession`);
        // nesse caso o pedido ainda não conta: volta com o pacote buscado.
        if bundle.is_none() {
            let has_session = next.session(&address).is_some_and(|s| s.has_session());
            let recent = self
                .recent
                .recreated
                .get(&sender.to_string())
                .is_some_and(|at| at.elapsed() < RECREATE_SESSION_AFTER);
            if !has_session || (count >= 2 && !recent) {
                if self.recent.recreated.len() >= MAX_TRACKED_COUNTERS {
                    self.recent.recreated.clear();
                }
                self.recent
                    .recreated
                    .insert(from.to_string(), Instant::now());
                return Err(DeviceError::NoSession);
            }
        }

        if self.recent.counters.len() >= MAX_TRACKED_COUNTERS {
            self.recent.counters.clear();
        }
        let counter = self
            .recent
            .counters
            .entry((sender.to_string(), id.to_owned()))
            .or_default();
        *counter += 1;
        if *counter >= MAX_INCOMING_RETRIES {
            return Ok(None);
        }
        let mut plaintext = content.encode();
        if is_group {
            // Junta a distribuição da Sender Key própria à mensagem: em protobuf,
            // concatenar duas `Message` equivale a juntá-las.
            let distribution = super::own_sender_key(&mut next, &from.to_string())?
                .distribution()
                .ok_or(DeviceError::Signal(crate::signal::SignalError::NoSession))?;
            plaintext.extend(sender_key_distribution_message(
                &from.to_string(),
                &distribution.encode(),
            ));
        } else if let Some(recipient) = recipient {
            plaintext = wrap_device_sent(&recipient.to_string(), &plaintext);
        }
        if bundle.is_some() {
            // O outro lado perdeu a sessão: começa outra com o pacote recebido (`ProcessBundle`).
            next.sessions.remove(&address);
        }
        let (kind, mut enc) = encrypt_pairwise(&mut next, &address, bundle.as_ref(), &plaintext)?;
        enc.attrs
            .push(("count".to_owned(), AttrValue::Text(count.to_string())));
        let mut children = vec![enc];
        if kind == EncKind::PreKey
            && let Some(account) = &next.account
        {
            children.push(Node {
                tag: "device-identity".to_owned(),
                attrs: Vec::new(),
                content: Content::Bytes(account.clone()),
            });
        }
        let mut attrs = vec![
            ("to".to_owned(), AttrValue::Jid(from.clone())),
            (
                "type".to_owned(),
                AttrValue::Text(content.stanza_type().to_owned()),
            ),
            ("id".to_owned(), AttrValue::Text(id.to_owned())),
            ("t".to_owned(), AttrValue::Text(t.to_owned())),
        ];
        if !is_group {
            attrs.push((
                "device_fanout".to_owned(),
                AttrValue::Text("false".to_owned()),
            ));
        }
        for key in ["participant", "recipient"] {
            if let Some(value) = receipt.attr(key) {
                attrs.push((key.to_owned(), value.clone()));
            }
        }
        if let Some(edit) = text_attr(receipt, "edit") {
            attrs.push(("edit".to_owned(), AttrValue::Text(edit.to_owned())));
        }
        self.commit(next)?;
        Ok(Some(Node {
            tag: "message".to_owned(),
            attrs,
            content: Content::Nodes(children),
        }))
    }
}

fn receipt_has_keys(receipt: &Node) -> bool {
    matches!(&receipt.content, Content::Nodes(children) if children.iter().any(|c| c.tag == "keys"))
}
