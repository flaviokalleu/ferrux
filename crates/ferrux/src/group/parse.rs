//! Respostas de IQ e metadados de grupo (whatsmeow `parseIQError`,
//! `parseGroupNode`, `parseParticipant`).

use crate::{AttrValue, Content, Jid, Node};

pub use crate::iq::{IqError, iq_result};

pub(super) fn attr_text<'a>(node: &'a Node, key: &str) -> Option<&'a str> {
    match node.attr(key)? {
        AttrValue::Text(value) => Some(value),
        AttrValue::Jid(_) => None,
    }
}

fn attr_jid(node: &Node, key: &str) -> Option<Jid> {
    match node.attr(key)? {
        AttrValue::Jid(jid) => Some(jid.clone()),
        AttrValue::Text(_) => None,
    }
}

fn children(node: &Node) -> &[Node] {
    match &node.content {
        Content::Nodes(nodes) => nodes,
        _ => &[],
    }
}

fn child<'a>(node: &'a Node, tag: &str) -> Option<&'a Node> {
    children(node).iter().find(|c| c.tag == tag)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Participant {
    pub jid: Jid,
    pub is_admin: bool,
    pub is_super_admin: bool,
    /// Código de falha por participante numa alteração (ex.: 403 privacidade).
    pub error: Option<u16>,
    /// O outro endereço do participante: `phone_number` quando `jid` é LID,
    /// `lid` quando `jid` é número.
    pub alternate: Option<Jid>,
}

impl Participant {
    /// Par `(LID, PN)` para o mapa do dispositivo, quando a resposta traz os dois.
    pub fn lid_mapping(&self) -> Option<(&Jid, &Jid)> {
        let alternate = self.alternate.as_ref()?;
        match &self.jid {
            Jid::Pair { server, .. } if server == "lid" => Some((&self.jid, alternate)),
            _ => Some((alternate, &self.jid)),
        }
    }
}

pub(crate) fn parse_participant(node: &Node) -> Option<Participant> {
    let kind = attr_text(node, "type");
    Some(Participant {
        jid: attr_jid(node, "jid")?,
        is_admin: matches!(kind, Some("admin" | "superadmin")),
        is_super_admin: kind == Some("superadmin"),
        error: attr_text(node, "error")
            .and_then(|e| e.parse().ok())
            .filter(|&e| e != 0),
        alternate: match attr_jid(node, "jid")? {
            Jid::Pair { server, .. } if server == "lid" => attr_jid(node, "phone_number"),
            Jid::Pair { server, .. } if server == "s.whatsapp.net" => attr_jid(node, "lid"),
            _ => None,
        },
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupInfo {
    pub jid: Option<Jid>,
    pub name: String,
    pub owner: Option<Jid>,
    pub created_at: Option<u64>,
    pub topic: Option<String>,
    pub topic_id: Option<String>,
    pub participants: Vec<Participant>,
    pub locked: bool,
    pub announce: bool,
    pub disappearing_secs: Option<u32>,
    pub join_approval: bool,
    pub admin_add_only: bool,
    pub is_community: bool,
    /// Comunidade a que o grupo pertence.
    pub linked_parent: Option<Jid>,
    /// Grupo de avisos da comunidade.
    pub is_default_sub_group: bool,
}

/// `<group id subject creator creation>` com seus filhos.
pub fn parse_group(node: &Node) -> Option<GroupInfo> {
    if node.tag != "group" {
        return None;
    }
    let id = attr_text(node, "id")?;
    let mut info = GroupInfo {
        jid: Some(Jid::Pair {
            user: Some(id.to_owned()),
            server: "g.us".into(),
        }),
        name: attr_text(node, "subject").unwrap_or_default().to_owned(),
        owner: attr_jid(node, "creator"),
        created_at: attr_text(node, "creation").and_then(|t| t.parse().ok()),
        ..GroupInfo::default()
    };
    for c in children(node) {
        match c.tag.as_str() {
            "participant" => info.participants.extend(parse_participant(c)),
            "description" => {
                if let Some(Content::Bytes(body)) = child(c, "body").map(|b| &b.content) {
                    info.topic = Some(String::from_utf8_lossy(body).into_owned());
                    info.topic_id = attr_text(c, "id").map(str::to_owned);
                }
            }
            "announcement" => info.announce = true,
            "parent" => info.is_community = true,
            "linked_parent" => info.linked_parent = attr_jid(c, "jid"),
            "default_sub_group" => info.is_default_sub_group = true,
            "locked" => info.locked = true,
            "ephemeral" => {
                info.disappearing_secs = attr_text(c, "expiration").and_then(|e| e.parse().ok())
            }
            "member_add_mode" => {
                info.admin_add_only = matches!(&c.content, Content::Text(m) if m == "admin_add")
                    || matches!(&c.content, Content::Bytes(m) if m == b"admin_add");
            }
            "membership_approval_mode" => {
                info.join_approval =
                    child(c, "group_join").and_then(|g| attr_text(g, "state")) != Some("off");
            }
            _ => {}
        }
    }
    Some(info)
}

/// Resultado de `add/remove/promote/demote`: um participante por pedido,
/// com `error` quando aquele não pôde ser alterado.
pub fn parse_participant_changes(result: &Node, tag: &str) -> Option<Vec<Participant>> {
    let action = child(result, tag)?;
    Some(
        children(action)
            .iter()
            .filter(|c| c.tag == "participant")
            .filter_map(parse_participant)
            .collect(),
    )
}

/// Código do `<invite code>` da resposta, já como link.
pub fn parse_invite_link(result: &Node) -> Option<String> {
    let code = attr_text(child(result, "invite")?, "code")?;
    Some(format!("{}{code}", super::iq::INVITE_LINK_PREFIX))
}

/// Grupos de `<groups><group/>…</groups>`.
pub fn parse_joined_groups(result: &Node) -> Option<Vec<GroupInfo>> {
    Some(
        children(child(result, "groups")?)
            .iter()
            .filter_map(parse_group)
            .collect(),
    )
}

/// Resultado da entrada por link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinResult {
    Joined(Jid),
    /// O grupo exige aprovação: o pedido ficou pendente.
    ApprovalRequested(Jid),
}

/// `<group jid>` ou `<membership_approval_request jid>`.
pub fn parse_joined_by_link(result: &Node) -> Option<JoinResult> {
    if let Some(request) = child(result, "membership_approval_request") {
        return attr_jid(request, "jid").map(JoinResult::ApprovalRequested);
    }
    attr_jid(child(result, "group")?, "jid").map(JoinResult::Joined)
}
