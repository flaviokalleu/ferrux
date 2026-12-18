//! Status (whatsmeow `broadcast.go`): privacidade de status e destinatários.
//! O envio é o de grupo para [`status_broadcast`] (`Device::encrypt_for_group`
//! e `message::group_message_stanza`), como `sendGroup` faz para `BroadcastServer`.

use crate::iq::{info_query, server_jid};
use crate::{AttrValue, Content, Jid, Node};

/// `status@broadcast` (`types.StatusBroadcastJID`).
pub fn status_broadcast() -> Jid {
    Jid::Pair {
        user: Some("status".into()),
        server: "broadcast".into(),
    }
}

/// Quem recebe os status por padrão.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusAudience {
    /// Todos os contatos.
    Contacts,
    /// Todos os contatos, menos os da lista.
    Except(Vec<Jid>),
    /// Só os da lista.
    Only(Vec<Jid>),
}

/// `<iq xmlns="status" type="get"><privacy/></iq>`.
pub fn status_privacy_query(id: &str) -> Node {
    let privacy = Node {
        tag: "privacy".into(),
        attrs: Vec::new(),
        content: Content::None,
    };
    info_query(
        id,
        "status",
        false,
        server_jid(),
        Content::Nodes(vec![privacy]),
    )
}

fn children(node: &Node) -> &[Node] {
    match &node.content {
        Content::Nodes(c) => c,
        _ => &[],
    }
}

/// Configuração padrão da resposta a [`status_privacy_query`]: a `<list
/// default="true">`, senão a primeira. Sem listas, todos os contatos (como
/// `DefaultStatusPrivacy`, também para o IQ 404). `None` se a lista escolhida
/// tiver tipo desconhecido.
pub fn parse_status_privacy(result: &Node) -> Option<StatusAudience> {
    let lists: Vec<&Node> = children(result)
        .iter()
        .filter(|c| c.tag == "privacy")
        .flat_map(children)
        .filter(|l| l.tag == "list")
        .collect();
    let chosen = lists
        .iter()
        .find(|l| matches!(l.attr("default"), Some(AttrValue::Text(v)) if v == "true"))
        .or(lists.first());
    let Some(list) = chosen else {
        return Some(StatusAudience::Contacts);
    };
    let users = || {
        children(list)
            .iter()
            .filter(|u| u.tag == "user")
            .filter_map(|u| match u.attr("jid") {
                Some(AttrValue::Jid(jid)) => Some(jid.clone()),
                _ => None,
            })
            .collect()
    };
    match list.attr("type") {
        Some(AttrValue::Text(t)) if t == "contacts" => Some(StatusAudience::Contacts),
        Some(AttrValue::Text(t)) if t == "blacklist" => Some(StatusAudience::Except(users())),
        Some(AttrValue::Text(t)) if t == "whitelist" => Some(StatusAudience::Only(users())),
        _ => None,
    }
}

/// Destinatários de um status, sempre com a própria conta no fim se faltar
/// (`getBroadcastListParticipants`). `contacts` são os contatos salvos com nome
/// completo: `DeviceState::saved_contacts`.
pub fn status_recipients(audience: &StatusAudience, contacts: &[Jid], own: &Jid) -> Vec<Jid> {
    let mut list: Vec<Jid> = match audience {
        StatusAudience::Only(list) => list.clone(),
        StatusAudience::Contacts => contacts.to_vec(),
        StatusAudience::Except(blocked) => contacts
            .iter()
            .filter(|c| !blocked.contains(c))
            .cloned()
            .collect(),
    };
    let user = |jid: &Jid| match jid {
        Jid::Pair { user, .. } => user.clone(),
        Jid::Device { user, .. } => Some(user.clone()),
        _ => None,
    };
    if !list.iter().any(|j| user(j) == user(own)) {
        list.push(own.clone());
    }
    list
}
