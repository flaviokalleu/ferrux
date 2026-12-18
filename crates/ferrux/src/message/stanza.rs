//! Stanzas de mensagem (whatsmeow `send.go`, `message.go`): ID, nó
//! `message` de saída com um `enc` por dispositivo e leitura do nó recebido.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use sha2::{Digest, Sha256};

use super::enc::{EncPayload, parse_enc};
use crate::{AttrValue, Content, Jid, Node};

/// Prefixo dos IDs gerados pelo cliente web (whatsmeow `WebMessageIDPrefix`).
pub const MESSAGE_ID_PREFIX: &str = "3EB0";

/// ID de mensagem como o whatsmeow `GenerateMessageID`: SHA-256 de
/// (segundos Unix BE ‖ `usuario@c.us` ‖ 16 bytes aleatórios), 9 primeiros
/// bytes em hexadecimal maiúsculo.
pub fn message_id(unix_seconds: u64, own_user: Option<&str>, random: &[u8; 16]) -> String {
    let mut hash = Sha256::new();
    hash.update(unix_seconds.to_be_bytes());
    if let Some(user) = own_user {
        hash.update(user.as_bytes());
        hash.update(b"@c.us");
    }
    hash.update(random);
    let digest = hash.finalize();
    let hex: String = digest[..9].iter().map(|b| format!("{b:02X}")).collect();
    format!("{MESSAGE_ID_PREFIX}{hex}")
}

fn text(value: &str) -> AttrValue {
    AttrValue::Text(value.to_owned())
}

/// `<message id to type><participants><to jid><enc/></to>...</participants>
/// [<device-identity/>]</message>`. `kind` e `edit` vêm de
/// `MessageContent::stanza_type` e `edit_attribute`. Inclua `device_identity`
/// quando algum `enc` for `pkmsg`.
pub fn message_stanza(
    id: &str,
    to: Jid,
    kind: &str,
    edit: Option<&str>,
    per_device: Vec<(Jid, Node)>,
    device_identity: Option<Vec<u8>>,
) -> Node {
    let participants = per_device
        .into_iter()
        .map(|(jid, enc)| Node {
            tag: "to".to_owned(),
            attrs: vec![("jid".to_owned(), AttrValue::Jid(jid))],
            content: Content::Nodes(vec![enc]),
        })
        .collect();
    let mut children = vec![Node {
        tag: "participants".to_owned(),
        attrs: Vec::new(),
        content: Content::Nodes(participants),
    }];
    if let Some(identity) = device_identity {
        children.push(Node {
            tag: "device-identity".to_owned(),
            attrs: Vec::new(),
            content: Content::Bytes(identity),
        });
    }
    let mut attrs = vec![("id".to_owned(), text(id)), ("type".to_owned(), text(kind))];
    if let Some(edit) = edit {
        attrs.push(("edit".to_owned(), text(edit)));
    }
    attrs.push(("to".to_owned(), AttrValue::Jid(to)));
    Node {
        tag: "message".to_owned(),
        attrs,
        content: Content::Nodes(children),
    }
}

/// Mensagem recebida, antes de decifrar.
#[derive(Clone, PartialEq, Eq)]
pub struct IncomingMessage {
    pub id: String,
    pub from: AttrValue,
    /// Remetente dentro de um grupo.
    pub participant: Option<AttrValue>,
    /// O outro endereço do remetente (número ou LID), como `SenderAlt` no
    /// whatsmeow: `participant_pn`/`participant_lid` em grupos,
    /// `sender_pn`/`sender_lid` em conversas individuais.
    pub sender_alt: Option<Jid>,
    pub kind: String,
    pub timestamp: Option<u64>,
    pub encrypted: Vec<EncPayload>,
}

impl std::fmt::Debug for IncomingMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IncomingMessage")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("encrypted", &self.encrypted.len())
            .finish_non_exhaustive()
    }
}

/// Lê um nó `message` recebido; `None` se faltar `id` ou `from`.
pub fn parse_incoming(node: &Node) -> Option<IncomingMessage> {
    if node.tag != "message" {
        return None;
    }
    let text_attr = |key| match node.attr(key) {
        Some(AttrValue::Text(t)) => Some(t.clone()),
        _ => None,
    };
    let encrypted = match &node.content {
        Content::Nodes(children) => children.iter().filter_map(parse_enc).collect(),
        _ => Vec::new(),
    };
    let jid_attr = |key| match node.attr(key) {
        Some(AttrValue::Jid(jid)) => Some(jid.clone()),
        _ => None,
    };
    let is_lid = |jid: &Jid| match jid {
        Jid::Pair { server, .. } => server == "lid" || server == "hosted.lid",
        Jid::Device { domain_type, .. } => matches!(domain_type, 0x01 | 0x81),
        _ => false,
    };
    let from = node.attr("from")?.clone();
    let sender_alt = match &from {
        AttrValue::Jid(Jid::Pair { server, .. }) if server == "g.us" || server == "broadcast" => {
            jid_attr("participant_pn").or_else(|| {
                (text_attr("addressing_mode").as_deref() != Some("lid"))
                    .then(|| jid_attr("participant_lid"))
                    .flatten()
            })
        }
        AttrValue::Jid(sender) if is_lid(sender) => jid_attr("sender_pn"),
        AttrValue::Jid(_) => jid_attr("sender_lid"),
        AttrValue::Text(_) => None,
    };
    Some(IncomingMessage {
        id: text_attr("id")?,
        sender_alt,
        from,
        participant: node.attr("participant").cloned(),
        kind: text_attr("type").unwrap_or_default(),
        timestamp: text_attr("t").and_then(|t| t.parse().ok()),
        encrypted,
    })
}

/// Forma `usuario.agente:dispositivo@servidor` (whatsmeow `ADString`).
fn ad_string(jid: &Jid) -> String {
    match jid {
        Jid::Device {
            user,
            domain_type,
            device,
        } => {
            let agent = if matches!(domain_type, 0x01 | 0x80 | 0x81) {
                0
            } else {
                *domain_type
            };
            let server = match domain_type {
                0x01 => "lid",
                0x80 => "hosted",
                0x81 => "hosted.lid",
                _ => "s.whatsapp.net",
            };
            format!("{user}.{agent}:{device}@{server}")
        }
        Jid::Pair { user, server } => {
            format!("{}.0:0@{server}", user.as_deref().unwrap_or_default())
        }
        other => other.to_string(),
    }
}

/// Atributo `phash` da mensagem de grupo (whatsmeow `participantListHashV2`).
pub fn participant_hash(devices: &[Jid]) -> String {
    let mut parts: Vec<String> = devices.iter().map(ad_string).collect();
    parts.sort();
    let digest = Sha256::digest(parts.concat().as_bytes());
    format!("2:{}", STANDARD_NO_PAD.encode(&digest[..6]))
}

/// Mensagem de grupo: a stanza 1:1 com `phash` e o `enc type="skmsg"` no fim.
pub fn group_message_stanza(
    id: &str,
    group: Jid,
    kind: &str,
    edit: Option<&str>,
    per_device: Vec<(Jid, Node)>,
    sender_key_message: Vec<u8>,
    device_identity: Option<Vec<u8>>,
) -> Node {
    let devices: Vec<Jid> = per_device.iter().map(|(jid, _)| jid.clone()).collect();
    let mut node = message_stanza(id, group, kind, edit, per_device, device_identity);
    node.attrs
        .push(("phash".to_owned(), text(&participant_hash(&devices))));
    if let Content::Nodes(children) = &mut node.content {
        children.push(Node {
            tag: "enc".to_owned(),
            attrs: vec![
                ("v".to_owned(), text("2")),
                ("type".to_owned(), text("skmsg")),
            ],
            content: Content::Bytes(sender_key_message),
        });
    }
    node
}
