//! Fase 5: canais pela MEX (whatsmeow `newsletter.go`), com JSON sintético no
//! formato das tags de `types/newsletter.go`.

use ferrux::newsletter::{
    create_newsletter, follow_newsletter, mute_newsletter, newsletter_info,
    newsletter_info_with_invite, parse_created_newsletter, parse_newsletter_info,
    parse_subscribed_newsletters, subscribed_newsletters,
};
use ferrux::{AttrValue, Content, Jid, Node};
use serde_json::json;

/// `(query_id, variables)` do pedido MEX.
fn mex(iq: &Node) -> (String, serde_json::Value) {
    let Content::Nodes(children) = &iq.content else {
        panic!()
    };
    let Some(AttrValue::Text(query_id)) = children[0].attr("query_id") else {
        panic!()
    };
    let Content::Bytes(payload) = &children[0].content else {
        panic!()
    };
    let body: serde_json::Value = serde_json::from_slice(payload).unwrap();
    (query_id.clone(), body["variables"].clone())
}

fn channel() -> Jid {
    Jid::Pair {
        user: Some("120363000000000099".into()),
        server: "newsletter".into(),
    }
}

#[test]
fn pedidos_de_canal() {
    let (query, vars) = mex(&newsletter_info("n1", &channel()));
    assert_eq!(query, "6563316087068696");
    assert_eq!(
        vars["input"],
        json!({ "key": "120363000000000099@newsletter", "type": "JID" })
    );
    assert_eq!(vars["fetch_viewer_metadata"], true);

    let (_, vars) = mex(&newsletter_info_with_invite(
        "n2",
        "https://whatsapp.com/channel/0029Va0000?src=x",
    ));
    assert_eq!(
        vars["input"],
        json!({ "key": "0029Va0000", "type": "INVITE" })
    );
    assert_eq!(vars["fetch_viewer_metadata"], false);
    let (_, vars) = mex(&newsletter_info_with_invite("n3", "0029Va0000"));
    assert_eq!(vars["input"]["key"], "0029Va0000");

    assert_eq!(
        mex(&subscribed_newsletters("n4")),
        ("6388546374527196".into(), json!({}))
    );
    let (query, vars) = mex(&create_newsletter("n5", "Avisos", ""));
    assert_eq!(
        (query.as_str(), vars),
        (
            "6234210096708695",
            json!({ "newsletter_input": { "name": "Avisos" } })
        )
    );
    assert_eq!(
        mex(&follow_newsletter("n6", &channel(), true)).0,
        "9926858900719341"
    );
    assert_eq!(
        mex(&follow_newsletter("n7", &channel(), false)).0,
        "6392786840836363"
    );
    assert_eq!(
        mex(&mute_newsletter("n8", &channel(), true)).0,
        "6274038279359549"
    );
    let (query, vars) = mex(&mute_newsletter("n9", &channel(), false));
    assert_eq!(
        (query.as_str(), vars),
        (
            "6068417879924485",
            json!({ "newsletter_id": "120363000000000099@newsletter" })
        )
    );
}

#[test]
fn leitura_de_canais() {
    let metadata = json!({
        "id": "120363000000000099@newsletter",
        "state": { "type": "active" },
        "thread_metadata": {
            "creation_time": "1700000000",
            "invite": "0029Va0000",
            "name": { "text": "Avisos", "id": "1", "update_time": "1700000000000000" },
            "description": { "text": "Canal de teste", "id": "2", "update_time": "0" },
            "subscribers_count": "42",
            "verification": "verified",
            "picture": { "id": "77", "url": "https://exemplo.invalid/c.jpg", "type": "image", "direct_path": "/c.jpg" },
            "preview": { "id": "77", "type": "preview" },
            "settings": { "reaction_codes": { "value": "all" } }
        },
        "viewer_metadata": { "mute": "on", "role": "owner" }
    });
    let info = parse_newsletter_info(&json!({ "xwa2_newsletter": metadata })).unwrap();
    assert_eq!(
        (
            info.name.as_str(),
            info.description.as_str(),
            info.state.as_str()
        ),
        ("Avisos", "Canal de teste", "active")
    );
    assert_eq!(
        (info.subscribers, info.created, info.verified),
        (Some(42), Some(1_700_000_000), true)
    );
    assert_eq!(
        (info.role.as_deref(), info.muted),
        (Some("owner"), Some(true))
    );
    assert_eq!(info.picture.as_ref().map(|p| p.id.as_str()), Some("77"));

    let created =
        parse_created_newsletter(&json!({ "xwa2_newsletter_create": { "id": "1@newsletter" } }))
            .unwrap();
    assert_eq!(
        (created.role, created.muted, created.subscribers),
        (None, None, None)
    );
    let list = parse_subscribed_newsletters(
        &json!({ "xwa2_newsletter_subscribed": [metadata, { "sem": "id" }] }),
    );
    assert_eq!(list.len(), 1, "entrada sem id é ignorada");
    assert!(parse_newsletter_info(&json!({})).is_none());
    assert!(parse_subscribed_newsletters(&json!({ "xwa2_newsletter_subscribed": 5 })).is_empty());
}

fn leaf(tag: &str, attrs: Vec<(&str, &str)>, content: Content) -> Node {
    Node {
        tag: tag.into(),
        attrs: attrs
            .into_iter()
            .map(|(k, v)| (k.into(), AttrValue::Text(v.into())))
            .collect(),
        content,
    }
}

#[test]
fn mensagens_reacoes_e_visualizacoes_de_canal() {
    use ferrux::message::{MessageContent, TextContext};
    use ferrux::newsletter::{
        mark_viewed, newsletter_message_updates, newsletter_messages, parse_live_updates_duration,
        parse_newsletter_messages, send_reaction, subscribe_live_updates,
    };
    let attr = |n: &Node, k: &str| match n.attr(k) {
        Some(AttrValue::Text(t)) => t.clone(),
        Some(AttrValue::Jid(j)) => j.to_string(),
        None => String::new(),
    };
    let first = |n: &Node| match &n.content {
        Content::Nodes(c) => c[0].clone(),
        _ => panic!(),
    };

    let list = first(&newsletter_messages("m1", &channel(), Some(20), Some(500)));
    assert_eq!(
        (
            attr(&list, "type"),
            attr(&list, "jid"),
            attr(&list, "count"),
            attr(&list, "before")
        ),
        (
            "jid".into(),
            "120363000000000099@newsletter".into(),
            "20".into(),
            "500".into()
        )
    );
    let updates = newsletter_message_updates("m2", &channel(), None, Some(1_700_000_000), None);
    assert_eq!(attr(&updates, "to"), "120363000000000099@newsletter");
    assert_eq!(
        (
            first(&updates).tag.as_str(),
            attr(&first(&updates), "since")
        ),
        ("message_updates", "1700000000".into())
    );
    let live = subscribe_live_updates("m3", &channel());
    assert_eq!(
        (attr(&live, "type"), first(&live).tag.as_str()),
        ("set".into(), "live_updates")
    );
    let answer = leaf(
        "iq",
        vec![],
        Content::Nodes(vec![leaf(
            "live_updates",
            vec![("duration", "300")],
            Content::None,
        )]),
    );
    assert_eq!(parse_live_updates_duration(&answer), Some(300));

    let viewed = mark_viewed("m4", &channel(), &[10, 11]);
    assert_eq!(
        (viewed.tag.as_str(), attr(&viewed, "type")),
        ("receipt", "view".into())
    );
    let Content::Nodes(items) = &first(&viewed).content else {
        panic!()
    };
    assert_eq!(
        items
            .iter()
            .map(|i| attr(i, "server_id"))
            .collect::<Vec<_>>(),
        ["10", "11"]
    );

    let react = send_reaction("m5", &channel(), 10, "👍");
    assert_eq!(
        (
            attr(&react, "type"),
            attr(&react, "server_id"),
            attr(&first(&react), "code")
        ),
        ("reaction".into(), "10".into(), "👍".into())
    );
    assert_eq!(attr(&react, "edit"), "");
    let unreact = send_reaction("m6", &channel(), 10, "");
    assert_eq!(
        (attr(&unreact, "edit"), attr(&first(&unreact), "code")),
        ("7".into(), String::new())
    );

    let content = MessageContent::Text {
        text: "novidade".into(),
        context: TextContext::default(),
    };
    let message = leaf(
        "message",
        vec![
            ("server_id", "10"),
            ("id", "N1"),
            ("type", "text"),
            ("t", "1700000000"),
        ],
        Content::Nodes(vec![
            leaf("plaintext", vec![], Content::Bytes(content.encode())),
            leaf("views_count", vec![("count", "12")], Content::None),
            leaf("forwards_count", vec![("count", "3")], Content::None),
            leaf(
                "reactions",
                vec![],
                Content::Nodes(vec![leaf(
                    "reaction",
                    vec![("code", "👍"), ("count", "5")],
                    Content::None,
                )]),
            ),
        ]),
    );
    let without_id = leaf("message", vec![("server_id", "11")], Content::None);
    let response = leaf(
        "iq",
        vec![],
        Content::Nodes(vec![leaf(
            "messages",
            vec![],
            Content::Nodes(vec![message.clone(), without_id]),
        )]),
    );
    let parsed = parse_newsletter_messages(&response).unwrap();
    assert_eq!(parsed.len(), 1, "sem id é ignorada");
    assert_eq!(
        (
            parsed[0].server_id,
            parsed[0].views,
            parsed[0].forwards,
            parsed[0].timestamp
        ),
        (10, 12, 3, Some(1_700_000_000))
    );
    assert_eq!(parsed[0].reactions, [("👍".to_owned(), 5)]);
    assert_eq!(parsed[0].content, Some(content));
    let wrapped = leaf(
        "iq",
        vec![],
        Content::Nodes(vec![leaf(
            "message_updates",
            vec![],
            Content::Nodes(vec![leaf(
                "messages",
                vec![],
                Content::Nodes(vec![message]),
            )]),
        )]),
    );
    assert_eq!(parse_newsletter_messages(&wrapped).unwrap().len(), 1);
    assert!(parse_newsletter_messages(&leaf("iq", vec![], Content::None)).is_none());
}
