//! IQs de grupos (whatsmeow `group.go`, `request.go`): `<iq xmlns="w:g2">`.

use crate::{AttrValue, Content, Jid, Node};

pub const GROUP_NAMESPACE: &str = "w:g2";
/// Prefixo dos links de convite (`InviteLinkPrefix`).
pub const INVITE_LINK_PREFIX: &str = "https://chat.whatsapp.com/";

pub(crate) fn text(value: &str) -> AttrValue {
    AttrValue::Text(value.to_owned())
}

fn leaf(tag: &str, attrs: Vec<(String, AttrValue)>) -> Node {
    Node {
        tag: tag.into(),
        attrs,
        content: Content::None,
    }
}

/// Servidor de grupos (`types.GroupServerJID`).
pub fn group_server() -> Jid {
    Jid::Pair {
        user: None,
        server: "g.us".into(),
    }
}

/// `<iq id type to xmlns="w:g2">child</iq>`.
pub fn group_iq(id: &str, set: bool, to: Jid, child: Node) -> Node {
    crate::iq::info_query(id, GROUP_NAMESPACE, set, to, Content::Nodes(vec![child]))
}

/// Participante de criação ou inclusão, com o token de privacidade
/// (`tctoken`) do contato quando houver.
#[derive(Clone, PartialEq, Eq)]
pub struct NewParticipant {
    pub jid: Jid,
    pub privacy_token: Option<Vec<u8>>,
}

impl std::fmt::Debug for NewParticipant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewParticipant")
            .field("jid", &self.jid)
            .finish_non_exhaustive()
    }
}

// shortcut: participante LID sem `phone_number` (exige o mapa LID→PN); usar JIDs de telefone até existir o mapa.
fn participant_node(p: &NewParticipant) -> Node {
    Node {
        tag: "participant".into(),
        attrs: vec![("jid".into(), AttrValue::Jid(p.jid.clone()))],
        content: match &p.privacy_token {
            Some(token) if !token.is_empty() => Content::Nodes(vec![Node {
                tag: "privacy".into(),
                attrs: vec![],
                content: Content::Bytes(token.clone()),
            }]),
            _ => Content::None,
        },
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CreateGroup {
    pub name: String,
    pub participants: Vec<NewParticipant>,
    /// Só administradores adicionam membros (`admin_add`).
    pub admin_add_only: bool,
    pub locked: bool,
    pub announce: bool,
    /// Mensagens temporárias, em segundos; 0 desativa.
    pub disappearing_secs: u32,
    pub join_approval: bool,
    /// Cria uma comunidade; o servidor cria junto o grupo de avisos.
    pub community: bool,
    /// Cria o grupo dentro desta comunidade.
    pub linked_parent: Option<Jid>,
}

/// `<create subject>`, na ordem do whatsmeow: participantes, modos,
/// travas, `ephemeral` e aprovação de entrada.
pub fn create_group(id: &str, req: &CreateGroup) -> Node {
    let mut children: Vec<Node> = req.participants.iter().map(participant_node).collect();
    let add_mode = if req.admin_add_only {
        "admin_add"
    } else {
        "all_member_add"
    };
    children.push(Node {
        tag: "member_add_mode".into(),
        attrs: vec![],
        content: Content::Text(add_mode.into()),
    });
    if req.community {
        children.push(leaf(
            "parent",
            vec![(
                "default_membership_approval_mode".into(),
                text("request_required"),
            )],
        ));
    } else {
        children.push(Node {
            tag: "member_share_group_history_mode".into(),
            attrs: vec![],
            content: Content::Text("all_member_share".into()),
        });
        if let Some(parent) = &req.linked_parent {
            children.push(Node {
                tag: "linked_parent".into(),
                attrs: vec![("jid".into(), AttrValue::Jid(parent.clone()))],
                content: Content::None,
            });
        }
    }
    if req.locked {
        children.push(leaf("locked", vec![]));
    }
    if req.announce {
        children.push(leaf("announcement", vec![]));
    }
    children.push(if req.disappearing_secs > 0 {
        leaf(
            "ephemeral",
            vec![
                (
                    "expiration".into(),
                    text(&req.disappearing_secs.to_string()),
                ),
                ("trigger".into(), text("1")),
            ],
        )
    } else {
        leaf("ephemeral", vec![("expiration".into(), text("0"))])
    });
    children.push(Node {
        tag: "membership_approval_mode".into(),
        attrs: vec![],
        content: Content::Nodes(vec![leaf(
            "group_join",
            vec![(
                "state".into(),
                text(if req.join_approval { "on" } else { "off" }),
            )],
        )]),
    });
    let attrs = if req.name.is_empty() {
        vec![]
    } else {
        vec![("subject".into(), text(&req.name))]
    };
    group_iq(
        id,
        true,
        group_server(),
        Node {
            tag: "create".into(),
            attrs,
            content: Content::Nodes(children),
        },
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParticipantChange {
    Add,
    Remove,
    Promote,
    Demote,
}

impl ParticipantChange {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Remove => "remove",
            Self::Promote => "promote",
            Self::Demote => "demote",
        }
    }
}

/// `<add|remove|promote|demote><participant jid/>...</…>`; o token de
/// privacidade só vai na inclusão.
pub fn update_participants(
    id: &str,
    group: Jid,
    change: ParticipantChange,
    participants: &[NewParticipant],
) -> Node {
    let content = participants
        .iter()
        .map(|p| {
            let mut node = participant_node(p);
            if change != ParticipantChange::Add {
                node.content = Content::None;
            }
            node
        })
        .collect();
    group_iq(
        id,
        true,
        group,
        Node {
            tag: change.tag().into(),
            attrs: vec![],
            content: Content::Nodes(content),
        },
    )
}

pub fn leave_group(id: &str, group: Jid) -> Node {
    let inner = Node {
        tag: "group".into(),
        attrs: vec![("id".into(), AttrValue::Jid(group))],
        content: Content::None,
    };
    group_iq(
        id,
        true,
        group_server(),
        Node {
            tag: "leave".into(),
            attrs: vec![],
            content: Content::Nodes(vec![inner]),
        },
    )
}

pub fn set_name(id: &str, group: Jid, name: &str) -> Node {
    group_iq(
        id,
        true,
        group,
        Node {
            tag: "subject".into(),
            attrs: vec![],
            content: Content::Bytes(name.as_bytes().to_vec()),
        },
    )
}

/// `<description id [prev]>`: texto vazio apaga (`delete="true"`).
pub fn set_description(
    id: &str,
    group: Jid,
    new_id: &str,
    previous_id: Option<&str>,
    topic: &str,
) -> Node {
    let mut attrs = vec![("id".into(), text(new_id))];
    if let Some(prev) = previous_id.filter(|p| !p.is_empty()) {
        attrs.push(("prev".into(), text(prev)));
    }
    let content = if topic.is_empty() {
        attrs.push(("delete".into(), text("true")));
        Content::None
    } else {
        Content::Nodes(vec![Node {
            tag: "body".into(),
            attrs: vec![],
            content: Content::Bytes(topic.as_bytes().to_vec()),
        }])
    };
    group_iq(
        id,
        true,
        group,
        Node {
            tag: "description".into(),
            attrs,
            content,
        },
    )
}

/// Só administradores editam os dados do grupo (`locked`/`unlocked`).
pub fn set_locked(id: &str, group: Jid, locked: bool) -> Node {
    group_iq(
        id,
        true,
        group,
        leaf(if locked { "locked" } else { "unlocked" }, vec![]),
    )
}

/// Só administradores enviam mensagens (`announcement`/`not_announcement`).
pub fn set_announce(id: &str, group: Jid, announce: bool) -> Node {
    group_iq(
        id,
        true,
        group,
        leaf(
            if announce {
                "announcement"
            } else {
                "not_announcement"
            },
            vec![],
        ),
    )
}

/// Link de convite; `reset` revoga o anterior e gera outro (IQ `set`).
pub fn invite_link(id: &str, group: Jid, reset: bool) -> Node {
    group_iq(id, reset, group, leaf("invite", vec![]))
}

/// Entra pelo código do link (aceita o link completo).
pub fn join_with_link(id: &str, code: &str) -> Node {
    let code = code.strip_prefix(INVITE_LINK_PREFIX).unwrap_or(code);
    group_iq(
        id,
        true,
        group_server(),
        leaf("invite", vec![("code".into(), text(code))]),
    )
}

/// Grupos de que a conta participa, com participantes e descrição.
pub fn joined_groups(id: &str) -> Node {
    let query = Node {
        tag: "participating".into(),
        attrs: vec![],
        content: Content::Nodes(vec![
            leaf("participants", vec![]),
            leaf("description", vec![]),
        ]),
    };
    group_iq(id, false, group_server(), query)
}

/// Metadados de um grupo (`<query request="interactive"/>`).
pub fn group_info(id: &str, group: Jid) -> Node {
    group_iq(
        id,
        false,
        group,
        leaf("query", vec![("request".into(), text("interactive"))]),
    )
}
