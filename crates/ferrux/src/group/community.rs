//! Comunidades (whatsmeow `group.go` `LinkGroup`, `UnlinkGroup`,
//! `GetSubGroups`, `GetLinkedGroupsParticipants`, `parseGroupLinkTargetNode`).

use super::iq::group_iq;
use super::parse::{Participant, attr_text as text, parse_participant};
use crate::{AttrValue, Content, Jid, Node};

/// `types.GroupLinkChangeTypeSub`.
const LINK_TYPE_SUB: &str = "sub_group";

fn node(tag: &str, attrs: Vec<(&str, AttrValue)>, content: Content) -> Node {
    Node {
        tag: tag.to_owned(),
        attrs: attrs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        content,
    }
}

fn group_ref(child: Jid) -> Node {
    node("group", vec![("jid", AttrValue::Jid(child))], Content::None)
}

/// Põe um grupo existente na comunidade `parent`.
pub fn link_group(id: &str, parent: Jid, child: Jid) -> Node {
    let link = node(
        "link",
        vec![("link_type", AttrValue::Text(LINK_TYPE_SUB.to_owned()))],
        Content::Nodes(vec![group_ref(child)]),
    );
    group_iq(
        id,
        true,
        parent,
        node("links", vec![], Content::Nodes(vec![link])),
    )
}

/// Tira o grupo `child` da comunidade `parent`.
pub fn unlink_group(id: &str, parent: Jid, child: Jid) -> Node {
    let unlink = node(
        "unlink",
        vec![("unlink_type", AttrValue::Text(LINK_TYPE_SUB.to_owned()))],
        Content::Nodes(vec![group_ref(child)]),
    );
    group_iq(id, true, parent, unlink)
}

/// Lista os grupos da comunidade.
pub fn sub_groups(id: &str, community: Jid) -> Node {
    group_iq(
        id,
        false,
        community,
        node("sub_groups", vec![], Content::None),
    )
}

/// Lista os participantes de todos os grupos da comunidade.
pub fn linked_groups_participants(id: &str, community: Jid) -> Node {
    group_iq(
        id,
        false,
        community,
        node("linked_groups_participants", vec![], Content::None),
    )
}

/// Grupo de uma comunidade (`GroupLinkTarget`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubGroup {
    pub jid: Jid,
    pub name: Option<String>,
    pub name_set_at: Option<u64>,
    /// Grupo de avisos.
    pub is_default: bool,
}

fn children<'a>(node: &'a Node, tag: &str) -> impl Iterator<Item = &'a Node> {
    let list: &[Node] = match &node.content {
        Content::Nodes(c) => c,
        _ => &[],
    };
    list.iter().filter(move |c| c.tag == tag)
}

/// `<group jid|id subject s_t>[<default_sub_group/>]` (`parseGroupLinkTargetNode`);
/// `None` sem `jid` nem `id`.
pub(super) fn parse_link_target(g: &Node) -> Option<SubGroup> {
    let jid = match g.attr("jid") {
        Some(AttrValue::Jid(jid)) => jid.clone(),
        _ => Jid::Pair {
            user: Some(text(g, "id")?.to_owned()),
            server: "g.us".into(),
        },
    };
    Some(SubGroup {
        jid,
        name: text(g, "subject").map(str::to_owned),
        name_set_at: text(g, "s_t").and_then(|t| t.parse().ok()),
        is_default: children(g, "default_sub_group").next().is_some(),
    })
}

/// `<sub_groups><group jid|id subject s_t>[<default_sub_group/>]` da resposta a
/// [`sub_groups`]; `None` sem `<sub_groups>`, e grupo sem `jid` nem `id` é ignorado.
pub fn parse_sub_groups(result: &Node) -> Option<Vec<SubGroup>> {
    let list = children(result, "sub_groups").next()?;
    Some(
        children(list, "group")
            .filter_map(parse_link_target)
            .collect(),
    )
}

/// Participantes da resposta a [`linked_groups_participants`]; cada um traz o
/// par número↔LID quando a resposta tem os dois (`Participant::lid_mapping`).
pub fn parse_linked_participants(result: &Node) -> Option<Vec<Participant>> {
    let list = children(result, "linked_groups_participants").next()?;
    Some(
        children(list, "participant")
            .filter_map(parse_participant)
            .collect(),
    )
}
