//! Fase 5: bloqueio e privacidade com a estrutura de whatsmeow @ 6986d87.

use ferrux::contacts::{
    BlockedContact, InvalidPrivacySetting, get_blocklist, parse_blocklist, parse_privacy_settings,
    set_privacy_setting, update_blocklist,
};
use ferrux::iq::{IqError, iq_result};
use ferrux::{AttrValue, Content, Jid, Node};

fn t(v: &str) -> AttrValue {
    AttrValue::Text(v.into())
}

fn lid(n: &str) -> Jid {
    Jid::Pair {
        user: Some(n.into()),
        server: "lid".into(),
    }
}

fn pn(n: &str) -> Jid {
    Jid::Pair {
        user: Some(n.into()),
        server: "s.whatsapp.net".into(),
    }
}

fn node(tag: &str, attrs: Vec<(&str, AttrValue)>, content: Content) -> Node {
    Node {
        tag: tag.into(),
        attrs: attrs.into_iter().map(|(k, v)| (k.into(), v)).collect(),
        content,
    }
}

fn item(iq: &Node) -> &Node {
    let Content::Nodes(c) = &iq.content else {
        panic!()
    };
    &c[0]
}

#[test]
fn bloqueia_e_desbloqueia_pelo_lid() {
    let block = update_blocklist("1", lid("9001"), Some(pn("5511900000001")), true);
    assert_eq!(
        (block.attr("xmlns"), block.attr("type")),
        (Some(&t("blocklist")), Some(&t("set")))
    );
    let i = item(&block);
    assert_eq!(i.attr("jid"), Some(&AttrValue::Jid(lid("9001"))));
    assert_eq!(i.attr("action"), Some(&t("block")));
    assert_eq!(i.attr("pn_jid"), Some(&AttrValue::Jid(pn("5511900000001"))));
    let unblock = update_blocklist("2", lid("9001"), Some(pn("5511900000001")), false);
    assert_eq!(
        (item(&unblock).attr("action"), item(&unblock).attr("pn_jid")),
        (Some(&t("unblock")), None)
    );
    assert_eq!(get_blocklist("3").content, Content::None);

    let response = node(
        "iq",
        vec![("id", t("3")), ("type", t("result"))],
        Content::Nodes(vec![node(
            "list",
            vec![("dhash", t("h"))],
            Content::Nodes(vec![
                node(
                    "item",
                    vec![
                        ("jid", AttrValue::Jid(lid("9001"))),
                        ("pn_jid", AttrValue::Jid(pn("1"))),
                        ("active", t("true")),
                    ],
                    Content::None,
                ),
                node("item", vec![("jid", t("sem-jid"))], Content::None),
            ]),
        )]),
    );
    let list = parse_blocklist(iq_result(&response, "3").unwrap()).unwrap();
    assert_eq!(
        list,
        [BlockedContact {
            lid: lid("9001"),
            phone: Some(pn("1")),
            active: true
        }],
        "item inválido ignorado"
    );
}

#[test]
fn privacidade_valida_categoria_e_valor() {
    let set = set_privacy_setting("1", "last", "contacts").unwrap();
    let category = item(item(&set));
    assert_eq!(
        (category.attr("name"), category.attr("value")),
        (Some(&t("last")), Some(&t("contacts")))
    );
    assert_eq!(
        set_privacy_setting("2", "readreceipts", "contacts"),
        Err(InvalidPrivacySetting)
    );
    assert_eq!(
        set_privacy_setting("3", "inventada", "all"),
        Err(InvalidPrivacySetting)
    );

    let response = node(
        "iq",
        vec![("id", t("4")), ("type", t("result"))],
        Content::Nodes(vec![node(
            "privacy",
            vec![],
            Content::Nodes(vec![
                node(
                    "category",
                    vec![("name", t("online")), ("value", t("match_last_seen"))],
                    Content::None,
                ),
                node("category", vec![("name", t("groupadd"))], Content::None),
            ]),
        )]),
    );
    assert_eq!(
        parse_privacy_settings(iq_result(&response, "4").unwrap()).unwrap(),
        [("online".to_owned(), "match_last_seen".to_owned())]
    );
    let refused = node(
        "iq",
        vec![("id", t("5")), ("type", t("error"))],
        Content::Nodes(vec![node("error", vec![("code", t("401"))], Content::None)]),
    );
    assert_eq!(
        iq_result(&refused, "5"),
        Err(IqError::NotAllowed { code: 401 })
    );
}

#[test]
fn contatos_do_app_state_e_push_names_ficam_salvos() {
    use ferrux::appstate::{AppAction, Mutation, Operation};
    use ferrux::device::{Device, DeviceState};
    use ferrux::status::{StatusAudience, status_recipients};
    use ferrux::store::EncryptedStore;
    use ferrux::{AttrValue, Content, Jid, KeyPair, Node};

    let dir = std::env::temp_dir().join(format!("ferrux-contatos-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let open = || {
        Device::open(EncryptedStore::new(dir.join("d.bin"), &[3; 32]), || {
            DeviceState::new(3, KeyPair::generate(), KeyPair::generate(), &[3; 64])
        })
        .unwrap()
    };
    let mutation = |operation, jid: &str, full: Option<&str>| Mutation {
        operation,
        index: vec!["contact".into(), jid.into()],
        index_mac: [0; 32],
        value_mac: [0; 32],
        version: 2,
        timestamp: None,
        action: AppAction::Contact {
            full_name: full.map(Into::into),
            first_name: full.map(|f| f.split(' ').next().unwrap().into()),
        },
    };
    let pn = |n: &str| Jid::Pair {
        user: Some(n.into()),
        server: "s.whatsapp.net".into(),
    };

    let mut device = open();
    device
        .apply_contacts(&[
            mutation(
                Operation::Set,
                "5511900000001@s.whatsapp.net",
                Some("Ana Souza"),
            ),
            mutation(
                Operation::Set,
                "5511900000002:3@s.whatsapp.net",
                Some("Bruno Lima"),
            ),
            mutation(Operation::Set, "5511900000003@s.whatsapp.net", None),
            mutation(Operation::Remove, "5511900000002@s.whatsapp.net", None),
        ])
        .unwrap();
    assert_eq!(
        device
            .state()
            .contact(&pn("5511900000001"))
            .unwrap()
            .first_name,
        "Ana"
    );
    assert_eq!(
        device.state().saved_contacts(),
        [pn("5511900000001")],
        "sem nome completo ou removido não entra"
    );

    // Mensagem (mesmo indecifrável) com `notify` grava o push name nos dois endereços.
    let message = Node {
        tag: "message".into(),
        attrs: vec![
            (
                "from".into(),
                AttrValue::Jid(Jid::Device {
                    user: "5511900000001".into(),
                    domain_type: 0,
                    device: 4,
                }),
            ),
            ("id".into(), AttrValue::Text("PN1".into())),
            ("notify".into(), AttrValue::Text("Aninha".into())),
            (
                "sender_lid".into(),
                AttrValue::Jid(Jid::Pair {
                    user: Some("930".into()),
                    server: "lid".into(),
                }),
            ),
        ],
        content: Content::None,
    };
    let events = device.handle_message(&message).unwrap();
    let changed: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            ferrux::device::Event::PushNameChanged { jid, old, new, .. } => {
                Some((jid.clone(), old.clone(), new.clone()))
            }
            _ => None,
        })
        .collect();
    let ana = Jid::Device {
        user: "5511900000001".into(),
        domain_type: 0,
        device: 0,
    };
    assert_eq!(
        changed,
        [(ana, String::new(), "Aninha".to_owned())],
        "JID sem aparelho e nome anterior vazio"
    );
    let mut again = message.clone();
    again.attrs.retain(|(k, _)| k != "id");
    again
        .attrs
        .push(("id".into(), AttrValue::Text("PN2".into())));
    let repeated = device.handle_message(&again).unwrap();
    assert!(
        !repeated
            .iter()
            .any(|e| matches!(e, ferrux::device::Event::PushNameChanged { .. })),
        "mesmo nome: sem evento"
    );
    drop(device);

    let device = open();
    assert_eq!(
        device
            .state()
            .contact(&pn("5511900000001"))
            .unwrap()
            .push_name,
        "Aninha",
        "persistido"
    );
    let lid = Jid::Pair {
        user: Some("930".into()),
        server: "lid".into(),
    };
    assert_eq!(device.state().contact(&lid).unwrap().push_name, "Aninha");
    let own = pn("5511900000009");
    assert_eq!(
        status_recipients(
            &StatusAudience::Contacts,
            &device.state().saved_contacts(),
            &own
        ),
        [pn("5511900000001"), own.clone()]
    );
    let _ = std::fs::remove_dir_all(&dir);
}
