//! Fase 5: status (whatsmeow `broadcast.go`) e envio local de ponta a ponta
//! entre dois dispositivos sintéticos.

use ferrux::device::{Device, DeviceState, Event};
use ferrux::message::{MessageContent, TextContext};
use ferrux::status::{
    StatusAudience, parse_status_privacy, status_broadcast, status_privacy_query, status_recipients,
};
use ferrux::store::EncryptedStore;
use ferrux::{AttrValue, Content, Jid, KeyPair, Node};

fn user(n: &str) -> Jid {
    Jid::Pair {
        user: Some(n.into()),
        server: "s.whatsapp.net".into(),
    }
}

fn leaf(tag: &str, attrs: Vec<(&str, AttrValue)>, children: Vec<Node>) -> Node {
    Node {
        tag: tag.into(),
        attrs: attrs.into_iter().map(|(k, v)| (k.into(), v)).collect(),
        content: if children.is_empty() {
            Content::None
        } else {
            Content::Nodes(children)
        },
    }
}

fn list(kind: &str, default: bool, users: &[&str]) -> Node {
    let mut attrs = vec![("type", AttrValue::Text(kind.into()))];
    if default {
        attrs.push(("default", AttrValue::Text("true".into())));
    }
    leaf(
        "list",
        attrs,
        users
            .iter()
            .map(|u| leaf("user", vec![("jid", AttrValue::Jid(user(u)))], vec![]))
            .collect(),
    )
}

fn response(lists: Vec<Node>) -> Node {
    leaf("iq", vec![], vec![leaf("privacy", vec![], lists)])
}

#[test]
fn privacidade_e_destinatarios_do_status() {
    let iq = status_privacy_query("s1");
    assert_eq!(iq.attr("xmlns"), Some(&AttrValue::Text("status".into())));

    assert_eq!(
        parse_status_privacy(&response(vec![])),
        Some(StatusAudience::Contacts),
        "sem listas: contatos"
    );
    let chosen = parse_status_privacy(&response(vec![
        list("whitelist", false, &["1"]),
        list("blacklist", true, &["2"]),
    ]));
    assert_eq!(
        chosen,
        Some(StatusAudience::Except(vec![user("2")])),
        "a lista padrão vence"
    );
    assert_eq!(
        parse_status_privacy(&response(vec![list("whitelist", false, &["3"])])),
        Some(StatusAudience::Only(vec![user("3")]))
    );
    assert_eq!(
        parse_status_privacy(&response(vec![list("outro", true, &[])])),
        None
    );

    let own = user("9");
    let contacts = [user("1"), user("2"), user("3")];
    assert_eq!(
        status_recipients(&StatusAudience::Contacts, &contacts, &own),
        [user("1"), user("2"), user("3"), user("9")]
    );
    assert_eq!(
        status_recipients(&StatusAudience::Except(vec![user("2")]), &contacts, &own),
        [user("1"), user("3"), user("9")]
    );
    let own_device = Jid::Device {
        user: "9".into(),
        domain_type: 0,
        device: 3,
    };
    assert_eq!(
        status_recipients(&StatusAudience::Only(vec![user("9")]), &[], &own_device),
        [user("9")],
        "a própria conta não se repete"
    );
}

#[test]
fn status_publicado_chega_ao_contato() {
    let dir = std::env::temp_dir().join(format!("ferrux-status-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let open = |name: &str, seed: u8| {
        Device::open(EncryptedStore::new(dir.join(name), &[seed; 32]), || {
            DeviceState::new(
                u32::from(seed),
                KeyPair::generate(),
                KeyPair::generate(),
                &[seed; 64],
            )
        })
        .unwrap()
    };
    let mut alice = open("a.bin", 1);
    let mut bob = open("b.bin", 2);
    let content = MessageContent::Text {
        text: "de férias".into(),
        context: TextContext::default(),
    };
    let broadcast = status_broadcast();
    let recipients = [(
        "5511900000002@s.whatsapp.net".to_owned(),
        Some(bob.state().bundle(None)),
    )];
    let sent = alice
        .encrypt_for_group(&broadcast.to_string(), &recipients, &content)
        .unwrap();

    // O que o servidor entrega a Bob: a distribuição em `pkmsg` e o `skmsg`.
    let (_, _, distribution) = &sent.per_device[0];
    let delivered = leaf(
        "message",
        vec![
            ("from", AttrValue::Jid(broadcast.clone())),
            ("participant", AttrValue::Jid(user("5511900000001"))),
            ("id", AttrValue::Text("ST1".into())),
            ("type", AttrValue::Text("text".into())),
        ],
        vec![
            distribution.clone(),
            leaf(
                "enc",
                vec![
                    ("v", AttrValue::Text("2".into())),
                    ("type", AttrValue::Text("skmsg".into())),
                ],
                vec![],
            ),
        ],
    );
    let mut delivered = delivered;
    if let Content::Nodes(children) = &mut delivered.content {
        children[1].content = Content::Bytes(sent.sender_key_message);
    }
    let events = bob.handle_message(&delivered).unwrap();
    assert!(
        matches!(&events[..], [Event::Message { chat, content: c, .. }] if chat == "status@broadcast" && *c == content),
        "{events:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
