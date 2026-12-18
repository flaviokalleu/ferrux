//! Avisos de mudança em grupos (`<notification type="w:gp2">`), como em
//! whatsmeow `parseGroupNotification`/`parseGroupChange`/`parseGroupCreate`.

use super::community::{SubGroup, parse_link_target};
use super::parse::{GroupInfo, parse_group};
use crate::{AttrValue, Content, Jid, Node};

fn attr_text<'a>(node: &'a Node, key: &str) -> Option<&'a str> {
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

/// Participantes de `<add|remove|promote|demote><participant jid/>…`.
fn participants(node: &Node) -> Vec<Jid> {
    children(node)
        .iter()
        .filter(|c| c.tag == "participant")
        .filter_map(|c| attr_jid(c, "jid"))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum GroupChangeKind {
    Joined {
        participants: Vec<Jid>,
        reason: Option<String>,
    },
    Left(Vec<Jid>),
    Promoted(Vec<Jid>),
    Demoted(Vec<Jid>),
    Locked(bool),
    Deleted {
        reason: Option<String>,
    },
    Renamed(String),
    /// `None`: descrição apagada.
    Description {
        id: String,
        text: Option<String>,
    },
    Announce(bool),
    InviteLink(String),
    /// Mensagens temporárias em segundos; `None` desativa.
    Disappearing(Option<u32>),
    JoinApproval(bool),
    Suspended(bool),
    /// Grupo posto numa comunidade; `link_type` é `sub_group`, `parent_group` ou `sibling_group`.
    Linked {
        link_type: String,
        group: SubGroup,
    },
    Unlinked {
        unlink_type: String,
        reason: Option<String>,
        group: SubGroup,
    },
    /// Elemento ainda não tratado.
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum GroupNotification {
    /// A conta foi incluída num grupo novo.
    Created {
        sender: Option<Jid>,
        reason: Option<String>,
        info: Box<GroupInfo>,
    },
    Changed {
        group: Jid,
        sender: Option<Jid>,
        timestamp: u64,
        changes: Vec<GroupChangeKind>,
    },
}

/// `None` se o nó não é um aviso de grupo ou falta um atributo obrigatório.
pub fn parse_group_notification(node: &Node) -> Option<GroupNotification> {
    if node.tag != "notification" || attr_text(node, "type") != Some("w:gp2") {
        return None;
    }
    let sender = attr_jid(node, "participant");
    if let [create] = children(node)
        && create.tag == "create"
    {
        let group = children(create).iter().find(|c| c.tag == "group")?;
        return Some(GroupNotification::Created {
            sender,
            reason: attr_text(create, "reason").map(str::to_owned),
            info: Box::new(parse_group(group)?),
        });
    }
    let group = attr_jid(node, "from")?;
    let timestamp = attr_text(node, "t")?.parse().ok()?;
    let changes = children(node)
        .iter()
        .map(parse_change)
        .collect::<Option<Vec<_>>>()?;
    Some(GroupNotification::Changed {
        group,
        sender,
        timestamp,
        changes,
    })
}

fn parse_change(c: &Node) -> Option<GroupChangeKind> {
    let owned = |key| attr_text(c, key).map(str::to_owned);
    Some(match c.tag.as_str() {
        "add" => GroupChangeKind::Joined {
            participants: participants(c),
            reason: owned("reason"),
        },
        "remove" => GroupChangeKind::Left(participants(c)),
        "promote" => GroupChangeKind::Promoted(participants(c)),
        "demote" => GroupChangeKind::Demoted(participants(c)),
        "locked" => GroupChangeKind::Locked(true),
        "unlocked" => GroupChangeKind::Locked(false),
        "delete" => GroupChangeKind::Deleted {
            reason: owned("reason"),
        },
        "subject" => {
            attr_text(c, "s_t")?.parse::<u64>().ok()?;
            GroupChangeKind::Renamed(owned("subject")?)
        }
        "description" => {
            let id = owned("id")?;
            if children(c).iter().any(|d| d.tag == "delete") {
                GroupChangeKind::Description { id, text: None }
            } else {
                let body = children(c).iter().find(|d| d.tag == "body")?;
                let Content::Bytes(bytes) = &body.content else {
                    return None;
                };
                GroupChangeKind::Description {
                    id,
                    text: Some(String::from_utf8_lossy(bytes).into_owned()),
                }
            }
        }
        "announcement" | "not_announcement" => {
            attr_text(c, "v_id")?;
            GroupChangeKind::Announce(c.tag == "announcement")
        }
        "invite" => GroupChangeKind::InviteLink(format!(
            "{}{}",
            super::INVITE_LINK_PREFIX,
            attr_text(c, "code")?
        )),
        "ephemeral" => {
            GroupChangeKind::Disappearing(Some(attr_text(c, "expiration")?.parse().ok()?))
        }
        "not_ephemeral" => GroupChangeKind::Disappearing(None),
        "membership_approval_mode" => {
            let join = children(c).iter().find(|d| d.tag == "group_join");
            GroupChangeKind::JoinApproval(join.and_then(|j| attr_text(j, "state")) != Some("off"))
        }
        "link" => GroupChangeKind::Linked {
            link_type: owned("link_type")?,
            group: parse_link_target(children(c).iter().find(|g| g.tag == "group")?)?,
        },
        "unlink" => GroupChangeKind::Unlinked {
            unlink_type: owned("unlink_type")?,
            reason: owned("unlink_reason"),
            group: parse_link_target(children(c).iter().find(|g| g.tag == "group")?)?,
        },
        "suspended" => GroupChangeKind::Suspended(true),
        "unsuspended" => GroupChangeKind::Suspended(false),
        other => GroupChangeKind::Other(other.to_owned()),
    })
}
