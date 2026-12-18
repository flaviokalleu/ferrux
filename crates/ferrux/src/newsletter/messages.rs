//! Mensagens de canal: listagem, atualizações (visualizações, encaminhamentos,
//! reações), atualizações ao vivo, reação e visualização (whatsmeow
//! `newsletter.go`, `notification.go` `parseNewsletterMessages`,
//! `handleNewsletterNotification`).

use crate::iq::{info_query, server_jid};
use crate::message::MessageContent;
use crate::{AttrValue, Content, Jid, Node};

fn node(tag: &str, attrs: Vec<(&str, AttrValue)>, content: Content) -> Node {
    Node {
        tag: tag.to_owned(),
        attrs: attrs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        content,
    }
}

fn text(value: impl ToString) -> AttrValue {
    AttrValue::Text(value.to_string())
}

fn children(node: &Node) -> &[Node] {
    match &node.content {
        Content::Nodes(c) => c,
        _ => &[],
    }
}

fn child<'a>(node: &'a Node, tag: &str) -> Option<&'a Node> {
    children(node).iter().find(|c| c.tag == tag)
}

fn attr<'a>(node: &'a Node, key: &str) -> Option<&'a str> {
    match node.attr(key)? {
        AttrValue::Text(t) => Some(t),
        AttrValue::Jid(_) => None,
    }
}

fn number(node: &Node, key: &str) -> Option<u64> {
    attr(node, key)?.parse().ok()
}

/// Mensagens do canal, das mais recentes para trás (`GetNewsletterMessages`).
pub fn newsletter_messages(
    id: &str,
    newsletter: &Jid,
    count: Option<u32>,
    before: Option<u64>,
) -> Node {
    let mut attrs = vec![
        ("type", text("jid")),
        ("jid", AttrValue::Jid(newsletter.clone())),
    ];
    attrs.extend(count.map(|c| ("count", text(c))));
    attrs.extend(before.map(|b| ("before", text(b))));
    info_query(
        id,
        "newsletter",
        false,
        server_jid(),
        Content::Nodes(vec![node("messages", attrs, Content::None)]),
    )
}

/// Contagens novas (visualizações, reações) desde `since` (Unix) ou depois de
/// `after` (`GetNewsletterMessageUpdates`).
pub fn newsletter_message_updates(
    id: &str,
    newsletter: &Jid,
    count: Option<u32>,
    since: Option<u64>,
    after: Option<u64>,
) -> Node {
    let mut attrs = Vec::new();
    attrs.extend(count.map(|c| ("count", text(c))));
    attrs.extend(since.map(|s| ("since", text(s))));
    attrs.extend(after.map(|a| ("after", text(a))));
    info_query(
        id,
        "newsletter",
        false,
        newsletter.clone(),
        Content::Nodes(vec![node("message_updates", attrs, Content::None)]),
    )
}

/// Pede atualizações ao vivo do canal (`NewsletterSubscribeLiveUpdates`); a
/// resposta diz por quantos segundos ([`parse_live_updates_duration`]).
pub fn subscribe_live_updates(id: &str, newsletter: &Jid) -> Node {
    info_query(
        id,
        "newsletter",
        true,
        newsletter.clone(),
        Content::Nodes(vec![node("live_updates", vec![], Content::None)]),
    )
}

pub fn parse_live_updates_duration(result: &Node) -> Option<u64> {
    number(child(result, "live_updates")?, "duration")
}

/// Conta visualizações das mensagens `server_ids` (`NewsletterMarkViewed`).
pub fn mark_viewed(id: &str, newsletter: &Jid, server_ids: &[u64]) -> Node {
    let items = server_ids
        .iter()
        .map(|s| node("item", vec![("server_id", text(s))], Content::None))
        .collect();
    node(
        "receipt",
        vec![
            ("to", AttrValue::Jid(newsletter.clone())),
            ("type", text("view")),
            ("id", text(id)),
        ],
        Content::Nodes(vec![node("list", vec![], Content::Nodes(items))]),
    )
}

/// Reage à mensagem `server_id`; reação vazia remove a anterior (`edit="7"`)
/// (`NewsletterSendReaction`). `id` é o da própria reação.
pub fn send_reaction(id: &str, newsletter: &Jid, server_id: u64, reaction: &str) -> Node {
    let mut attrs = vec![
        ("to", AttrValue::Jid(newsletter.clone())),
        ("id", text(id)),
        ("server_id", text(server_id)),
        ("type", text("reaction")),
    ];
    let mut reaction_attrs = Vec::new();
    if reaction.is_empty() {
        attrs.push(("edit", text("7")));
    } else {
        reaction_attrs.push(("code", text(reaction)));
    }
    node(
        "message",
        attrs,
        Content::Nodes(vec![node("reaction", reaction_attrs, Content::None)]),
    )
}

/// Mensagem de canal (`types.NewsletterMessage`). `content` só vem na listagem.
#[derive(Debug, Clone, PartialEq)]
pub struct NewsletterMessage {
    pub server_id: u64,
    pub id: String,
    pub kind: String,
    pub timestamp: Option<u64>,
    pub views: u64,
    pub forwards: u64,
    /// `(emoji, contagem)`.
    pub reactions: Vec<(String, u64)>,
    pub content: Option<MessageContent>,
}

/// `<message server_id id type t>` com `plaintext`, `views_count`,
/// `forwards_count` e `reactions`. Sem `server_id` ou `id`, é ignorada.
fn parse_messages(list: &Node) -> Vec<NewsletterMessage> {
    children(list)
        .iter()
        .filter(|m| m.tag == "message")
        .filter_map(|m| {
            let count = |tag| child(m, tag).and_then(|c| number(c, "count")).unwrap_or(0);
            Some(NewsletterMessage {
                server_id: number(m, "server_id")?,
                id: attr(m, "id")?.to_owned(),
                kind: attr(m, "type").unwrap_or_default().to_owned(),
                timestamp: number(m, "t"),
                views: count("views_count"),
                forwards: count("forwards_count"),
                reactions: child(m, "reactions")
                    .map(|r| {
                        children(r)
                            .iter()
                            .filter_map(|x| {
                                Some((attr(x, "code")?.to_owned(), number(x, "count")?))
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                content: match child(m, "plaintext").map(|p| &p.content) {
                    Some(Content::Bytes(bytes)) => MessageContent::decode(bytes),
                    _ => None,
                },
            })
        })
        .collect()
}

/// Mensagens da resposta a [`newsletter_messages`] (`<messages>`) ou a
/// [`newsletter_message_updates`] (`<message_updates><messages>`).
pub fn parse_newsletter_messages(result: &Node) -> Option<Vec<NewsletterMessage>> {
    let list = child(result, "messages")
        .or_else(|| child(child(result, "message_updates")?, "messages"))?;
    Some(parse_messages(list))
}

/// Atualização ao vivo de um canal (`events.NewsletterLiveUpdate`).
#[derive(Debug, Clone, PartialEq)]
pub struct NewsletterLiveUpdate {
    pub newsletter: Jid,
    pub timestamp: u64,
    pub messages: Vec<NewsletterMessage>,
}

/// `<notification type="newsletter" from t><live_updates>[<messages>]…`;
/// `None` se não for esse aviso ou faltar `from`/`t`.
pub fn parse_live_update(notification: &Node) -> Option<NewsletterLiveUpdate> {
    if notification.tag != "notification" || attr(notification, "type") != Some("newsletter") {
        return None;
    }
    let Some(AttrValue::Jid(newsletter)) = notification.attr("from") else {
        return None;
    };
    let live = child(notification, "live_updates")?;
    Some(NewsletterLiveUpdate {
        newsletter: newsletter.clone(),
        timestamp: number(notification, "t")?,
        messages: parse_messages(child(live, "messages").unwrap_or(live)),
    })
}
