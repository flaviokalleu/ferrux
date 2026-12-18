//! Descoberta de dispositivos por usync (whatsmeow `user.go` `usync`,
//! `GetUserDevices`, `parseDeviceList`).

use crate::{AttrValue, Content, Jid, Node};

const DOMAIN_USER: u8 = 0x00;
const DOMAIN_LID: u8 = 0x01;
const DOMAIN_HOSTED: u8 = 0x80;
const DOMAIN_HOSTED_LID: u8 = 0x81;

fn text(value: &str) -> AttrValue {
    AttrValue::Text(value.to_owned())
}

fn node(tag: &str, attrs: Vec<(&str, AttrValue)>, content: Content) -> Node {
    Node {
        tag: tag.to_owned(),
        attrs: attrs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        content,
    }
}

fn children(node: &Node) -> &[Node] {
    match &node.content {
        Content::Nodes(children) => children,
        _ => &[],
    }
}

fn child<'a>(node: &'a Node, tag: &str) -> Option<&'a Node> {
    children(node).iter().find(|c| c.tag == tag)
}

/// `<iq xmlns="usync" type="get" to="s.whatsapp.net">` pedindo a lista de
/// dispositivos (`devices version="2"`, contexto `message`).
pub fn device_query(iq_id: &str, sid: &str, users: &[Jid]) -> Node {
    let list = users
        .iter()
        .map(|jid| {
            node(
                "user",
                vec![("jid", AttrValue::Jid(jid.clone()))],
                Content::None,
            )
        })
        .collect();
    let usync = node(
        "usync",
        vec![
            ("sid", text(sid)),
            ("mode", text("query")),
            ("last", text("true")),
            ("index", text("0")),
            ("context", text("message")),
        ],
        Content::Nodes(vec![
            node(
                "query",
                vec![],
                Content::Nodes(vec![node(
                    "devices",
                    vec![("version", text("2"))],
                    Content::None,
                )]),
            ),
            node("list", vec![], Content::Nodes(list)),
        ]),
    );
    node(
        "iq",
        vec![
            ("id", text(iq_id)),
            ("xmlns", text("usync")),
            ("type", text("get")),
            (
                "to",
                AttrValue::Jid(Jid::Pair {
                    user: None,
                    server: "s.whatsapp.net".to_owned(),
                }),
            ),
        ],
        Content::Nodes(vec![usync]),
    )
}

/// Usuário de um JID, se for de usuário comum ou LID; `(usuario, é_lid)`.
fn user_of(jid: &Jid) -> Option<(&str, bool)> {
    match jid {
        Jid::Pair {
            user: Some(user),
            server,
        } if server == "s.whatsapp.net" => Some((user, false)),
        Jid::Pair {
            user: Some(user),
            server,
        } if server == "lid" => Some((user, true)),
        Jid::Device {
            user, domain_type, ..
        } => Some((user, *domain_type & 0x01 == 0x01)),
        _ => None,
    }
}

/// Dispositivos de um nó `user` da resposta. Entradas inválidas são ignoradas.
pub fn parse_device_list(user: &Node) -> Vec<Jid> {
    let Some(AttrValue::Jid(jid)) = user.attr("jid") else {
        return Vec::new();
    };
    let Some((user_part, is_lid)) = user_of(jid) else {
        return Vec::new();
    };
    let Some(list) = child(user, "devices").and_then(|d| child(d, "device-list")) else {
        return Vec::new();
    };
    children(list)
        .iter()
        .filter(|d| d.tag == "device")
        .filter_map(|d| {
            let id = match d.attr("id")? {
                AttrValue::Text(id) => id.parse::<u8>().ok()?,
                _ => return None,
            };
            let hosted = matches!(d.attr("is_hosted"), Some(AttrValue::Text(v)) if v == "true");
            let domain_type = match (hosted, is_lid) {
                (false, false) => DOMAIN_USER,
                (false, true) => DOMAIN_LID,
                (true, false) => DOMAIN_HOSTED,
                (true, true) => DOMAIN_HOSTED_LID,
            };
            Some(Jid::Device {
                user: user_part.to_owned(),
                domain_type,
                device: id,
            })
        })
        .collect()
}

/// Todos os dispositivos de uma resposta usync (`<iq><usync><list><user>`).
pub fn parse_device_response(iq: &Node) -> Vec<Jid> {
    child(iq, "usync")
        .and_then(|u| child(u, "list"))
        .map(|list| {
            children(list)
                .iter()
                .filter(|u| u.tag == "user")
                .flat_map(parse_device_list)
                .collect()
        })
        .unwrap_or_default()
}
