//! Pedido ao aparelho principal das mensagens que não deu para decifrar
//! (whatsmeow `retry.go` `immediateRequestMessageFromPhone`, `send.go`
//! `BuildUnavailableMessageRequest`, `BuildMessageKey` e
//! `preparePeerMessageNode`).

use super::contacts::non_ad;
use super::lid::user_on;
use super::{Device, DeviceError, encrypt_pairwise};
use crate::message::{EncKind, MessageContent, MessageKey, parse_incoming};
use crate::store::StateStore;
use crate::{AttrValue, Content, Jid, Node};

fn pair(user: &str, server: &str) -> Jid {
    Jid::Pair {
        user: Some(user.to_owned()),
        server: server.to_owned(),
    }
}

fn node(tag: &str, attrs: Vec<(&str, AttrValue)>, content: Content) -> Node {
    Node {
        tag: tag.to_owned(),
        attrs: attrs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        content,
    }
}

impl<S: StateStore> Device<S> {
    /// Grava a própria conta: `<device jid lid>` do `pair-success`.
    pub fn set_own_jid(&mut self, pn: &Jid, lid: Option<&Jid>) -> Result<(), DeviceError> {
        let mut next = self.state.clone();
        next.own_pn = user_on(pn, "s.whatsapp.net").map(str::to_owned);
        next.own_lid = lid.and_then(|l| user_on(l, "lid")).map(str::to_owned);
        if let (Some(pn), Some(lid)) = (&next.own_pn, &next.own_lid) {
            next.put_lid_mapping(&pair(lid, "lid"), &pair(pn, "s.whatsapp.net"));
        }
        self.commit(next)
    }

    fn is_own(&self, jid: &Jid) -> bool {
        let state = &self.state;
        user_on(jid, "s.whatsapp.net").is_some_and(|u| state.own_pn.as_deref() == Some(u))
            || user_on(jid, "lid").is_some_and(|u| state.own_lid.as_deref() == Some(u))
    }

    /// `true` se `jid` é o aparelho principal da própria conta (dispositivo 0).
    pub(crate) fn is_own_primary(&self, jid: &Jid) -> bool {
        let device = match jid {
            Jid::Device { device, .. } => *device,
            _ => 0,
        };
        device == 0 && self.is_own(jid)
    }

    /// Chave de `message` (`BuildMessageKey`): de outra pessoa, leva o
    /// remetente como `participant` em grupos.
    fn unavailable_key(&self, message: &Node) -> Option<MessageKey> {
        let incoming = parse_incoming(message)?;
        let AttrValue::Jid(from) = &incoming.from else {
            return None;
        };
        let sender = match &incoming.participant {
            Some(AttrValue::Jid(p)) => p,
            Some(AttrValue::Text(_)) => return None,
            None => from,
        };
        let is_chat_of_users = matches!(from, Jid::Pair { server, .. } if matches!(server.as_str(), "s.whatsapp.net" | "lid" | "msgr"))
            || matches!(from, Jid::Device { .. });
        let from_me = self.is_own(sender);
        let chat = match message.attr("recipient") {
            Some(AttrValue::Jid(recipient)) if from_me && is_chat_of_users => non_ad(recipient),
            _ => non_ad(from),
        };
        Some(MessageKey {
            remote_jid: chat.to_string(),
            from_me,
            id: incoming.id,
            participant: (!from_me && !is_chat_of_users).then(|| non_ad(sender).to_string()),
        })
    }

    /// Mensagem `category="peer"` ao aparelho principal pedindo `message`
    /// de novo. `None` sem a própria conta gravada ou se o nó não for uma
    /// mensagem. Sem sessão com o aparelho principal, `Err(NoSession)`.
    pub fn request_from_phone(
        &mut self,
        request_id: &str,
        message: &Node,
    ) -> Result<Option<Node>, DeviceError> {
        let Some(own_pn) = self.state.own_pn.clone() else {
            return Ok(None);
        };
        let Some(key) = self.unavailable_key(message) else {
            return Ok(None);
        };
        // A cifragem vai para o LID da conta, quando conhecido (`GetLIDForPN`).
        let address = match &self.state.own_lid {
            Some(lid) => format!("{lid}@lid"),
            None => format!("{own_pn}@s.whatsapp.net"),
        };
        let content = MessageContent::RequestUnavailable { keys: vec![key] };
        let mut next = self.state.clone();
        let (kind, enc) = encrypt_pairwise(&mut next, &address, None, &content.encode())?;
        let mut children = vec![
            node(
                "meta",
                vec![("appdata", AttrValue::Text("default".into()))],
                Content::None,
            ),
            enc,
        ];
        if kind == EncKind::PreKey
            && let Some(account) = &next.account
        {
            children.push(node(
                "device-identity",
                vec![],
                Content::Bytes(account.clone()),
            ));
        }
        self.commit(next)?;
        Ok(Some(node(
            "message",
            vec![
                ("id", AttrValue::Text(request_id.to_owned())),
                ("type", AttrValue::Text("text".into())),
                ("category", AttrValue::Text("peer".into())),
                ("to", AttrValue::Jid(pair(&own_pn, "s.whatsapp.net"))),
            ],
            Content::Nodes(children),
        )))
    }
}
