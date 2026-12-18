//! Presença e estado de digitação (whatsmeow `presence.go`, `types/presence.go`).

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

/// `<presence type="available|unavailable" name="..."/>`. O nome é exigido
/// pelo whatsmeow em contas do WhatsApp (`ErrNoPushName`).
pub fn presence_node(available: bool, push_name: &str) -> Node {
    Node {
        tag: "presence".into(),
        attrs: vec![
            (
                "type".into(),
                text(if available {
                    "available"
                } else {
                    "unavailable"
                }),
            ),
            ("name".into(), text(push_name)),
        ],
        content: Content::None,
    }
}

/// `<presence type="subscribe" to=jid>`, com `<tctoken>` quando houver o
/// token de privacidade do contato.
pub fn subscribe_presence(to: Jid, privacy_token: Option<&[u8]>) -> Node {
    Node {
        tag: "presence".into(),
        attrs: vec![
            ("type".into(), text("subscribe")),
            ("to".into(), AttrValue::Jid(to)),
        ],
        content: match privacy_token {
            Some(token) => Content::Nodes(vec![Node {
                tag: "tctoken".into(),
                attrs: vec![],
                content: Content::Bytes(token.to_vec()),
            }]),
            None => Content::None,
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatState {
    /// Digitando; `audio` = gravando áudio.
    Composing {
        audio: bool,
    },
    Paused,
}

/// `<chatstate to=jid><composing [media="audio"]/></chatstate>` ou `<paused/>`.
pub fn chat_state_node(to: Jid, state: ChatState) -> Node {
    let child = match state {
        ChatState::Composing { audio } => Node {
            tag: "composing".into(),
            attrs: if audio {
                vec![("media".into(), text("audio"))]
            } else {
                vec![]
            },
            content: Content::None,
        },
        ChatState::Paused => Node {
            tag: "paused".into(),
            attrs: vec![],
            content: Content::None,
        },
    };
    Node {
        tag: "chatstate".into(),
        attrs: vec![("to".into(), AttrValue::Jid(to))],
        content: Content::Nodes(vec![child]),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresenceUpdate {
    pub from: Jid,
    pub available: bool,
    /// Visto por último (Unix), quando o contato permite.
    pub last_seen: Option<u64>,
}

/// Presença recebida. Como no whatsmeow, só `type="unavailable"` marca
/// ausência; `last="deny"` não traz horário.
pub fn parse_presence(node: &Node) -> Option<PresenceUpdate> {
    if node.tag != "presence" {
        return None;
    }
    let last_seen = match attr_text(node, "last") {
        None | Some("" | "deny") => None,
        Some(value) => Some(value.parse().ok()?),
    };
    Some(PresenceUpdate {
        from: attr_jid(node, "from")?,
        available: attr_text(node, "type") != Some("unavailable"),
        last_seen,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatStateUpdate {
    pub chat: Jid,
    /// Quem digita, em grupos (obrigatório lá, como no whatsmeow).
    pub sender: Option<Jid>,
    pub state: ChatState,
}

/// `chatstate` recebido: um filho `composing` (com `media`) ou `paused`.
pub fn parse_chat_state(node: &Node) -> Option<ChatStateUpdate> {
    if node.tag != "chatstate" {
        return None;
    }
    let chat = attr_jid(node, "from")?;
    let is_group =
        matches!(&chat, Jid::Pair { server, .. } if server == "g.us" || server == "broadcast");
    let sender = attr_jid(node, "participant");
    if is_group && sender.is_none() {
        return None;
    }
    let Content::Nodes(children) = &node.content else {
        return None;
    };
    let [child] = children.as_slice() else {
        return None;
    };
    let state = match child.tag.as_str() {
        "composing" => ChatState::Composing {
            audio: attr_text(child, "media") == Some("audio"),
        },
        "paused" => ChatState::Paused,
        _ => return None,
    };
    Some(ChatStateUpdate {
        chat,
        sender,
        state,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{decode_node, encode_node};

    fn user(n: &str) -> Jid {
        Jid::Pair {
            user: Some(n.into()),
            server: "s.whatsapp.net".into(),
        }
    }

    #[test]
    fn envia_e_le_presenca_e_digitacao() {
        let node = chat_state_node(user("5511"), ChatState::Composing { audio: true });
        let roundtrip = decode_node(&encode_node(&node).unwrap()).unwrap();
        assert_eq!(roundtrip, node);
        let mut incoming = node.clone();
        incoming.attrs = vec![("from".into(), AttrValue::Jid(user("5511")))];
        assert_eq!(
            parse_chat_state(&incoming),
            Some(ChatStateUpdate {
                chat: user("5511"),
                sender: None,
                state: ChatState::Composing { audio: true }
            })
        );
        let group = Jid::Pair {
            user: Some("1-2".into()),
            server: "g.us".into(),
        };
        incoming.attrs = vec![("from".into(), AttrValue::Jid(group))];
        assert_eq!(parse_chat_state(&incoming), None, "grupo sem participant");

        let presence = Node {
            tag: "presence".into(),
            attrs: vec![
                ("from".into(), AttrValue::Jid(user("5511"))),
                ("type".into(), text("unavailable")),
                ("last".into(), text("1700000000")),
            ],
            content: Content::None,
        };
        assert_eq!(
            parse_presence(&presence),
            Some(PresenceUpdate {
                from: user("5511"),
                available: false,
                last_seen: Some(1_700_000_000)
            })
        );
        let mut deny = presence.clone();
        deny.attrs[2].1 = text("deny");
        assert_eq!(parse_presence(&deny).unwrap().last_seen, None);
        deny.attrs[2].1 = text("x");
        assert_eq!(parse_presence(&deny), None);
        assert_eq!(
            subscribe_presence(user("1"), Some(b"t")).content,
            Content::Nodes(vec![Node {
                tag: "tctoken".into(),
                attrs: vec![],
                content: Content::Bytes(b"t".to_vec())
            }])
        );
        assert_eq!(presence_node(true, "Ana").attrs[0].1, text("available"));
    }
}
