//! Bloqueio e privacidade (whatsmeow `user.go` `UpdateBlocklist`,
//! `GetBlocklist`, `parseBlocklist`; `privacysettings.go`; `types/user.go`).

use crate::iq::{info_query, server_jid};
use crate::{AttrValue, Content, Jid, Node};

fn text(value: &str) -> AttrValue {
    AttrValue::Text(value.to_owned())
}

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

fn child<'a>(node: &'a Node, tag: &str) -> Option<&'a Node> {
    match &node.content {
        Content::Nodes(nodes) => nodes.iter().find(|c| c.tag == tag),
        _ => None,
    }
}

/// Lista de bloqueados (`<iq xmlns="blocklist" type="get">`).
pub fn get_blocklist(id: &str) -> Node {
    info_query(id, "blocklist", false, server_jid(), Content::None)
}

/// Bloqueia ou desbloqueia. O servidor identifica pelo LID; ao bloquear, o
/// número (`pn_jid`) vai junto quando conhecido.
pub fn update_blocklist(id: &str, lid: Jid, phone: Option<Jid>, block: bool) -> Node {
    let mut attrs = vec![
        ("jid".to_owned(), AttrValue::Jid(lid)),
        (
            "action".to_owned(),
            text(if block { "block" } else { "unblock" }),
        ),
    ];
    if let (true, Some(phone)) = (block, phone) {
        attrs.push(("pn_jid".to_owned(), AttrValue::Jid(phone)));
    }
    let item = Node {
        tag: "item".into(),
        attrs,
        content: Content::None,
    };
    info_query(
        id,
        "blocklist",
        true,
        server_jid(),
        Content::Nodes(vec![item]),
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockedContact {
    pub lid: Jid,
    pub phone: Option<Jid>,
    pub active: bool,
}

impl BlockedContact {
    /// Par `(LID, PN)` quando o bloqueio está ativo, como `parseBlocklist`.
    pub fn lid_mapping(&self) -> Option<(&Jid, &Jid)> {
        self.active.then_some(())?;
        Some((&self.lid, self.phone.as_ref()?))
    }
}

/// `<list dhash><item jid pn_jid active/>…</list>` da resposta.
pub fn parse_blocklist(result: &Node) -> Option<Vec<BlockedContact>> {
    let Content::Nodes(items) = &child(result, "list")?.content else {
        return Some(Vec::new());
    };
    Some(
        items
            .iter()
            .filter_map(|item| {
                Some(BlockedContact {
                    lid: attr_jid(item, "jid")?,
                    phone: attr_jid(item, "pn_jid"),
                    active: attr_text(item, "active") == Some("true"),
                })
            })
            .collect(),
    )
}

/// Categorias de privacidade e os valores que o whatsmeow documenta para
/// cada uma (`types/user.go`).
const PRIVACY_VALUES: &[(&str, &[&str])] = &[
    (
        "groupadd",
        &["all", "contacts", "contact_blacklist", "none"],
    ),
    ("last", &["all", "contacts", "contact_blacklist", "none"]),
    ("status", &["all", "contacts", "contact_blacklist", "none"]),
    ("profile", &["all", "contacts", "contact_blacklist", "none"]),
    ("readreceipts", &["all", "none"]),
    ("online", &["all", "match_last_seen"]),
    ("calladd", &["all", "known"]),
    ("messages", &["all", "contacts"]),
    ("defense", &["on_standard", "off"]),
    ("stickers", &["contacts", "contact_allowlist", "none"]),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidPrivacySetting;

impl std::fmt::Display for InvalidPrivacySetting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("categoria ou valor de privacidade desconhecido")
    }
}

impl std::error::Error for InvalidPrivacySetting {}

pub fn get_privacy_settings(id: &str) -> Node {
    let privacy = Node {
        tag: "privacy".into(),
        attrs: vec![],
        content: Content::None,
    };
    info_query(
        id,
        "privacy",
        false,
        server_jid(),
        Content::Nodes(vec![privacy]),
    )
}

/// `<privacy><category name value/></privacy>`; recusa combinações que o
/// servidor não aceita antes de enviar.
pub fn set_privacy_setting(
    id: &str,
    name: &str,
    value: &str,
) -> Result<Node, InvalidPrivacySetting> {
    let allowed = PRIVACY_VALUES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| *v)
        .ok_or(InvalidPrivacySetting)?;
    if !allowed.contains(&value) {
        return Err(InvalidPrivacySetting);
    }
    let category = Node {
        tag: "category".into(),
        attrs: vec![("name".into(), text(name)), ("value".into(), text(value))],
        content: Content::None,
    };
    let privacy = Node {
        tag: "privacy".into(),
        attrs: vec![],
        content: Content::Nodes(vec![category]),
    };
    Ok(info_query(
        id,
        "privacy",
        true,
        server_jid(),
        Content::Nodes(vec![privacy]),
    ))
}

/// Pares `(categoria, valor)` de `<privacy><category/>…</privacy>`.
pub fn parse_privacy_settings(result: &Node) -> Option<Vec<(String, String)>> {
    let Content::Nodes(categories) = &child(result, "privacy")?.content else {
        return Some(Vec::new());
    };
    Some(
        categories
            .iter()
            .filter(|c| c.tag == "category")
            .filter_map(|c| {
                Some((
                    attr_text(c, "name")?.to_owned(),
                    attr_text(c, "value")?.to_owned(),
                ))
            })
            .collect(),
    )
}
