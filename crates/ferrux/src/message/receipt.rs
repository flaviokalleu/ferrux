//! Recibos (whatsmeow `receipt.go`, `types/presence.go`) e estado de entrega.

use crate::{AttrValue, Content, Node};

/// Tipo do recibo (`type` do nó `receipt`; ausente = entregue).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReceiptKind {
    Delivered,
    Sender,
    Read,
    ReadSelf,
    Played,
    PlayedSelf,
    Inactive,
    PeerMsg,
    Retry,
    ServerError,
    HistorySync,
    Other(String),
}

impl ReceiptKind {
    fn attr(&self) -> Option<&str> {
        Some(match self {
            Self::Delivered => return None,
            Self::Sender => "sender",
            Self::Read => "read",
            Self::ReadSelf => "read-self",
            Self::Played => "played",
            Self::PlayedSelf => "played-self",
            Self::Inactive => "inactive",
            Self::PeerMsg => "peer_msg",
            Self::Retry => "retry",
            Self::ServerError => "server-error",
            Self::HistorySync => "hist_sync",
            Self::Other(other) => other,
        })
    }

    fn parse(value: Option<&str>) -> Self {
        match value {
            None | Some("") => Self::Delivered,
            Some("sender") => Self::Sender,
            Some("read") => Self::Read,
            Some("read-self") => Self::ReadSelf,
            Some("played") => Self::Played,
            Some("played-self") => Self::PlayedSelf,
            Some("inactive") => Self::Inactive,
            Some("peer_msg") => Self::PeerMsg,
            Some("retry") => Self::Retry,
            Some("server-error") => Self::ServerError,
            Some("hist_sync") => Self::HistorySync,
            Some(other) => Self::Other(other.to_owned()),
        }
    }
}

fn with_type(mut attrs: Vec<(String, AttrValue)>, kind: &ReceiptKind) -> Vec<(String, AttrValue)> {
    if let Some(value) = kind.attr() {
        attrs.push(("type".to_owned(), AttrValue::Text(value.to_owned())));
    }
    attrs
}

/// Recibo de uma mensagem recebida: `to` = `from` dela, repassando
/// `recipient` e `participant` (whatsmeow `buildBaseReceipt`).
pub fn receipt_for(message: &Node, id: &str, kind: &ReceiptKind) -> Option<Node> {
    let mut attrs = vec![
        ("id".to_owned(), AttrValue::Text(id.to_owned())),
        ("to".to_owned(), message.attr("from")?.clone()),
    ];
    for key in ["recipient", "participant"] {
        if let Some(value) = message.attr(key) {
            attrs.push((key.to_owned(), value.clone()));
        }
    }
    Some(Node {
        tag: "receipt".to_owned(),
        attrs: with_type(attrs, kind),
        content: Content::None,
    })
}

/// Recibo de leitura (ou reprodução) de várias mensagens de um chat
/// (whatsmeow `MarkRead`): a primeira vai em `id`, as demais em `<list>`.
pub fn read_receipt(
    chat: AttrValue,
    ids: &[&str],
    unix_seconds: u64,
    participant: Option<AttrValue>,
    kind: &ReceiptKind,
) -> Option<Node> {
    let (first, rest) = ids.split_first()?;
    let mut attrs = vec![
        ("id".to_owned(), AttrValue::Text((*first).to_owned())),
        ("to".to_owned(), chat),
        ("t".to_owned(), AttrValue::Text(unix_seconds.to_string())),
    ];
    if let Some(participant) = participant {
        attrs.push(("participant".to_owned(), participant));
    }
    let content = if rest.is_empty() {
        Content::None
    } else {
        let items = rest
            .iter()
            .map(|id| Node {
                tag: "item".to_owned(),
                attrs: vec![("id".to_owned(), AttrValue::Text((*id).to_owned()))],
                content: Content::None,
            })
            .collect();
        Content::Nodes(vec![Node {
            tag: "list".to_owned(),
            attrs: Vec::new(),
            content: Content::Nodes(items),
        }])
    };
    Some(Node {
        tag: "receipt".to_owned(),
        attrs: with_type(attrs, kind),
        content,
    })
}

/// Recibo recebido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receipt {
    pub kind: ReceiptKind,
    pub from: AttrValue,
    pub participant: Option<AttrValue>,
    pub ids: Vec<String>,
    pub timestamp: Option<u64>,
}

/// Lê um nó `receipt` recebido, com os IDs extras de `<list>`.
pub fn parse_receipt(node: &Node) -> Option<Receipt> {
    if node.tag != "receipt" {
        return None;
    }
    let text_attr = |n: &Node, key| match n.attr(key) {
        Some(AttrValue::Text(t)) => Some(t.clone()),
        _ => None,
    };
    let mut ids = vec![text_attr(node, "id")?];
    if let Content::Nodes(children) = &node.content {
        for list in children.iter().filter(|c| c.tag == "list") {
            if let Content::Nodes(items) = &list.content {
                ids.extend(
                    items
                        .iter()
                        .filter(|i| i.tag == "item")
                        .filter_map(|i| text_attr(i, "id")),
                );
            }
        }
    }
    Some(Receipt {
        kind: ReceiptKind::parse(text_attr(node, "type").as_deref()),
        from: node.attr("from")?.clone(),
        participant: node.attr("participant").cloned(),
        ids,
        timestamp: text_attr(node, "t").and_then(|t| t.parse().ok()),
    })
}

/// Estado de entrega de uma mensagem enviada. Só avança: um recibo atrasado
/// de entrega não desfaz uma leitura.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeliveryStatus {
    Pending,
    /// O servidor confirmou (`ack`).
    Sent,
    Delivered,
    Read,
    Played,
}

impl DeliveryStatus {
    /// Aplica um recibo do destinatário.
    pub fn apply(self, kind: &ReceiptKind) -> Self {
        let next = match kind {
            ReceiptKind::Delivered | ReceiptKind::Inactive => Self::Delivered,
            ReceiptKind::Read => Self::Read,
            ReceiptKind::Played => Self::Played,
            _ => return self,
        };
        self.max(next)
    }
}

/// `ack` de um nó recebido (whatsmeow `sendAck`): `class` = tag, `id`, `to` =
/// `from`, repassando `participant` e `recipient`; `type` exceto em `message`.
pub fn ack_for(node: &Node) -> Option<Node> {
    let mut attrs = vec![
        ("class".to_owned(), AttrValue::Text(node.tag.clone())),
        ("id".to_owned(), node.attr("id")?.clone()),
        ("to".to_owned(), node.attr("from")?.clone()),
    ];
    for key in ["participant", "recipient"] {
        if let Some(value) = node.attr(key) {
            attrs.push((key.to_owned(), value.clone()));
        }
    }
    if node.tag != "message"
        && let Some(kind) = node.attr("type")
    {
        attrs.push(("type".to_owned(), kind.clone()));
    }
    Some(Node { tag: "ack".to_owned(), attrs, content: Content::None })
}
