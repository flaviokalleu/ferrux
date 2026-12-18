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

/// `<iq xmlns="usync" type="get" to="s.whatsapp.net"><usync sid mode last
/// index context><query>protocolos</query><list>usuários</list></usync>`.
fn usync_iq(
    iq_id: &str,
    sid: &str,
    mode: &str,
    context: &str,
    query: Vec<Node>,
    users: Vec<Node>,
) -> Node {
    let usync = node(
        "usync",
        vec![
            ("sid", text(sid)),
            ("mode", text(mode)),
            ("last", text("true")),
            ("index", text("0")),
            ("context", text(context)),
        ],
        Content::Nodes(vec![
            node("query", vec![], Content::Nodes(query)),
            node("list", vec![], Content::Nodes(users)),
        ]),
    );
    let server = Jid::Pair {
        user: None,
        server: "s.whatsapp.net".to_owned(),
    };
    crate::iq::info_query(iq_id, "usync", false, server, Content::Nodes(vec![usync]))
}

fn devices_protocol() -> Node {
    node("devices", vec![("version", text("2"))], Content::None)
}

/// Lista de dispositivos (`devices version="2"`, modo `query`, contexto `message`).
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
    usync_iq(
        iq_id,
        sid,
        "query",
        "message",
        vec![devices_protocol()],
        list,
    )
}

/// Dados do usuário (whatsmeow `GetUserInfo`: modo `full`, contexto
/// `background`): nome verificado, recado, foto, dispositivos e LID. Cada
/// usuário leva o seu token de privacidade (`tctoken`) quando houver.
pub fn user_info_query(iq_id: &str, sid: &str, users: &[(Jid, Option<Vec<u8>>)]) -> Node {
    let query = vec![
        node(
            "business",
            vec![],
            Content::Nodes(vec![node("verified_name", vec![], Content::None)]),
        ),
        node("status", vec![], Content::None),
        node("picture", vec![], Content::None),
        devices_protocol(),
        node("lid", vec![], Content::None),
    ];
    let list = users
        .iter()
        .map(|(jid, token)| {
            let content = match token {
                Some(token) if !token.is_empty() => {
                    Content::Nodes(vec![node("tctoken", vec![], Content::Bytes(token.clone()))])
                }
                _ => Content::None,
            };
            node("user", vec![("jid", AttrValue::Jid(jid.clone()))], content)
        })
        .collect();
    usync_iq(iq_id, sid, "full", "background", query, list)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserInfo {
    pub jid: Jid,
    pub lid: Option<Jid>,
    /// Recado do perfil.
    pub status: Option<String>,
    pub picture_id: Option<String>,
    pub devices: Vec<Jid>,
}

impl UserInfo {
    /// Par `(LID, PN)` para o mapa do dispositivo.
    pub fn lid_mapping(&self) -> Option<(&Jid, &Jid)> {
        Some((self.lid.as_ref()?, &self.jid))
    }
}

/// Usuários de uma resposta a [`user_info_query`].
pub fn parse_user_info(iq: &Node) -> Vec<UserInfo> {
    let Some(list) = child(iq, "usync").and_then(|u| child(u, "list")) else {
        return Vec::new();
    };
    children(list)
        .iter()
        .filter(|u| u.tag == "user")
        .filter_map(|u| {
            let Some(AttrValue::Jid(jid)) = u.attr("jid") else {
                return None;
            };
            let status = match child(u, "status").map(|s| &s.content) {
                Some(Content::Bytes(bytes)) => Some(String::from_utf8_lossy(bytes).into_owned()),
                Some(Content::Text(text)) => Some(text.clone()),
                _ => None,
            };
            let picture_id = match child(u, "picture").and_then(|p| p.attr("id")) {
                Some(AttrValue::Text(id)) => Some(id.clone()),
                _ => None,
            };
            let lid = match child(u, "lid").and_then(|l| l.attr("val")) {
                Some(AttrValue::Jid(lid)) => Some(lid.clone()),
                _ => None,
            };
            Some(UserInfo {
                jid: jid.clone(),
                lid,
                status,
                picture_id,
                devices: parse_device_list(u),
            })
        })
        .collect()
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
