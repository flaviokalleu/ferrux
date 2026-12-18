//! Fase 5: mapa PN↔LID persistente, alimentado pelas respostas de grupo e
//! de bloqueio, e usado para montar o bloqueio pelo número.

use ferrux::contacts::{BlockedContact, update_blocklist};
use ferrux::device::{Device, DeviceState};
use ferrux::group::parse_group;
use ferrux::store::EncryptedStore;
use ferrux::{AttrValue, Content, Jid, KeyPair, Node};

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

fn participant(attrs: Vec<(&str, Jid)>) -> Node {
    Node {
        tag: "participant".into(),
        attrs: attrs
            .into_iter()
            .map(|(k, v)| (k.into(), AttrValue::Jid(v)))
            .collect(),
        content: Content::None,
    }
}

#[test]
fn mapa_um_para_um_persistente_e_usado_no_bloqueio() {
    let dir = std::env::temp_dir().join(format!("ferrux-lid-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let open = || {
        Device::open(EncryptedStore::new(dir.join("b.bin"), &[2; 32]), || {
            DeviceState::new(2, KeyPair::generate(), KeyPair::generate(), &[2; 64])
        })
        .unwrap()
    };
    let mut device = open();

    let group = Node {
        tag: "group".into(),
        attrs: vec![("id".into(), AttrValue::Text("120363000000000001".into()))],
        content: Content::Nodes(vec![
            participant(vec![
                ("jid", lid("900")),
                ("phone_number", pn("5511900000001")),
            ]),
            participant(vec![("jid", pn("5511900000002")), ("lid", lid("901"))]),
            participant(vec![("jid", pn("5511900000003"))]),
        ]),
    };
    let info = parse_group(&group).unwrap();
    device
        .put_lid_mappings(info.participants.iter().filter_map(|p| p.lid_mapping()))
        .unwrap();
    assert_eq!(
        device.state().lid_for_pn(&pn("5511900000001")),
        Some(lid("900"))
    );
    assert_eq!(
        device.state().pn_for_lid(&lid("901")),
        Some(pn("5511900000002"))
    );
    assert_eq!(device.state().lid_for_pn(&pn("5511900000003")), None);

    // 1:1: o número ganha LID novo (o antigo some) e o LID muda de número.
    device
        .put_lid_mappings([
            (&lid("902"), &pn("5511900000001")),
            (&lid("901"), &pn("5511900000009")),
        ])
        .unwrap();
    assert_eq!(device.state().pn_for_lid(&lid("900")), None);
    assert_eq!(device.state().lid_for_pn(&pn("5511900000002")), None);
    assert_eq!(
        device.state().lid_for_pn(&pn("5511900000009")),
        Some(lid("901"))
    );

    // Pares inválidos e repetidos não mudam nada.
    device
        .put_lid_mappings([(&pn("1"), &lid("2")), (&lid("902"), &pn("5511900000001"))])
        .unwrap();
    let blocked = BlockedContact {
        lid: lid("903"),
        phone: Some(pn("5511900000004")),
        active: true,
    };
    let inactive = BlockedContact {
        lid: lid("904"),
        phone: Some(pn("5511900000005")),
        active: false,
    };
    device
        .put_lid_mappings(
            [blocked.lid_mapping(), inactive.lid_mapping()]
                .into_iter()
                .flatten(),
        )
        .unwrap();
    drop(device);

    let device = open();
    assert_eq!(
        device.state().lid_for_pn(&pn("5511900000001")),
        Some(lid("902")),
        "persistido"
    );
    assert_eq!(
        device.state().lid_for_pn(&pn("5511900000004")),
        Some(lid("903"))
    );
    assert_eq!(
        device.state().lid_for_pn(&pn("5511900000005")),
        None,
        "bloqueio inativo não mapeia"
    );

    // Bloquear pelo número: o LID vem do mapa e o número vai em `pn_jid`.
    let number = pn("5511900000001");
    let iq = update_blocklist(
        "b1",
        device.state().lid_for_pn(&number).unwrap(),
        Some(number),
        true,
    );
    let Content::Nodes(items) = &iq.content else {
        panic!()
    };
    assert_eq!(items[0].attr("jid"), Some(&AttrValue::Jid(lid("902"))));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn consulta_de_usuario_traz_lid_recado_foto_e_dispositivos() {
    use ferrux::message::{parse_user_info, user_info_query};
    let iq = user_info_query(
        "q1",
        "sid1",
        &[
            (pn("5511900000001"), Some(vec![1, 2])),
            (pn("5511900000002"), None),
        ],
    );
    let Content::Nodes(usync) = &iq.content else {
        panic!()
    };
    assert_eq!(usync[0].attr("mode"), Some(&AttrValue::Text("full".into())));
    assert_eq!(
        usync[0].attr("context"),
        Some(&AttrValue::Text("background".into()))
    );
    let Content::Nodes(parts) = &usync[0].content else {
        panic!()
    };
    let Content::Nodes(protocols) = &parts[0].content else {
        panic!()
    };
    let tags: Vec<&str> = protocols.iter().map(|n| n.tag.as_str()).collect();
    assert_eq!(tags, ["business", "status", "picture", "devices", "lid"]);
    let Content::Nodes(users) = &parts[1].content else {
        panic!()
    };
    assert!(matches!(&users[0].content, Content::Nodes(t) if t[0].tag == "tctoken"));
    assert_eq!(users[1].content, Content::None);

    let leaf = |tag: &str, attrs: Vec<(&str, AttrValue)>, content: Content| Node {
        tag: tag.into(),
        attrs: attrs.into_iter().map(|(k, v)| (k.into(), v)).collect(),
        content,
    };
    let response = leaf(
        "iq",
        vec![],
        Content::Nodes(vec![leaf(
            "usync",
            vec![],
            Content::Nodes(vec![leaf(
                "list",
                vec![],
                Content::Nodes(vec![leaf(
                    "user",
                    vec![("jid", AttrValue::Jid(pn("5511900000001")))],
                    Content::Nodes(vec![
                        leaf("status", vec![], Content::Bytes(b"ocupado".to_vec())),
                        leaf(
                            "picture",
                            vec![("id", AttrValue::Text("P1".into()))],
                            Content::None,
                        ),
                        leaf(
                            "lid",
                            vec![("val", AttrValue::Jid(lid("905")))],
                            Content::None,
                        ),
                        leaf(
                            "devices",
                            vec![],
                            Content::Nodes(vec![leaf(
                                "device-list",
                                vec![],
                                Content::Nodes(vec![leaf(
                                    "device",
                                    vec![("id", AttrValue::Text("0".into()))],
                                    Content::None,
                                )]),
                            )]),
                        ),
                    ]),
                )]),
            )]),
        )]),
    );
    let users = parse_user_info(&response);
    assert_eq!(users.len(), 1);
    assert_eq!(
        (users[0].status.as_deref(), users[0].picture_id.as_deref()),
        (Some("ocupado"), Some("P1"))
    );
    assert_eq!(users[0].devices.len(), 1);
    assert_eq!(
        users[0].lid_mapping(),
        Some((&lid("905"), &pn("5511900000001")))
    );
}

#[test]
fn mensagens_recebidas_alimentam_o_mapa() {
    use ferrux::message::{MessageContent, TextContext};
    let dir = std::env::temp_dir().join(format!("ferrux-lid-msg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let device = |name: &str, seed: u8| {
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
    let mut alice = device("a.bin", 1);
    let mut bob = device("b.bin", 2);
    let content = MessageContent::Text {
        text: "oi".into(),
        context: TextContext::default(),
    };
    let (_, enc) = alice
        .encrypt_for("bob", Some(&bob.state().bundle(None)), &content)
        .unwrap();
    let lid_device = Jid::Device {
        user: "906".into(),
        domain_type: 0x01,
        device: 0,
    };
    let message = Node {
        tag: "message".into(),
        attrs: vec![
            ("from".into(), AttrValue::Jid(lid_device)),
            ("id".into(), AttrValue::Text("M1".into())),
            ("type".into(), AttrValue::Text("text".into())),
            ("sender_pn".into(), AttrValue::Jid(pn("5511900000006"))),
        ],
        content: Content::Nodes(vec![enc]),
    };
    assert_eq!(bob.handle_message(&message).unwrap().len(), 1);
    drop(bob);
    let bob = device("b.bin", 2);
    assert_eq!(
        bob.state().lid_for_pn(&pn("5511900000006")),
        Some(lid("906")),
        "gravado com a mensagem"
    );

    let group_message = Node {
        tag: "message".into(),
        attrs: vec![
            (
                "from".into(),
                AttrValue::Jid(Jid::Pair {
                    user: Some("1-2".into()),
                    server: "g.us".into(),
                }),
            ),
            ("participant".into(), AttrValue::Jid(lid("907"))),
            ("participant_pn".into(), AttrValue::Jid(pn("5511900000007"))),
            ("id".into(), AttrValue::Text("G1".into())),
        ],
        content: Content::None,
    };
    let parsed = ferrux::message::parse_incoming(&group_message).unwrap();
    assert_eq!(parsed.sender_alt, Some(pn("5511900000007")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sessao_do_numero_migra_para_o_lid() {
    use ferrux::message::{MessageContent, TextContext};
    let dir = std::env::temp_dir().join(format!("ferrux-lid-mig-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let device = |name: &str, seed: u8| {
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
    let mut alice = device("a.bin", 3);
    let mut bob = device("b.bin", 4);
    let pn_device = Jid::Device {
        user: "5511900000008".into(),
        domain_type: 0,
        device: 2,
    };
    let message = |id: &str, enc: Node, alt: Option<Jid>| Node {
        tag: "message".into(),
        attrs: [
            ("from".into(), AttrValue::Jid(pn_device.clone())),
            ("id".into(), AttrValue::Text(id.into())),
            ("type".into(), AttrValue::Text("text".into())),
        ]
        .into_iter()
        .chain(alt.map(|a| ("sender_lid".into(), AttrValue::Jid(a))))
        .collect(),
        content: Content::Nodes(vec![enc]),
    };
    let text = |t: &str| MessageContent::Text {
        text: t.into(),
        context: TextContext::default(),
    };

    // 1ª mensagem: LID desconhecido, sessão fica no número.
    let (_, enc) = alice
        .encrypt_for("bob", Some(&bob.state().bundle(None)), &text("um"))
        .unwrap();
    assert_eq!(
        bob.handle_message(&message("M1", enc, None)).unwrap().len(),
        1
    );
    assert!(
        bob.state()
            .session("5511900000008:2@s.whatsapp.net")
            .is_some()
    );

    // 2ª: chega `sender_lid`; a sessão passa ao LID e continua decifrando.
    let (_, enc) = alice.encrypt_for("bob", None, &text("dois")).unwrap();
    let events = bob
        .handle_message(&message("M2", enc, Some(lid("908"))))
        .unwrap();
    assert!(
        matches!(&events[..], [ferrux::device::Event::Message { .. }]),
        "{events:?}"
    );
    assert!(
        bob.state()
            .session("5511900000008:2@s.whatsapp.net")
            .is_none()
    );
    assert!(bob.state().session("908:2@lid").is_some());
    assert!(bob.state().identity("908:2@lid").is_some());

    // 3ª, sem atributo: o mapa gravado leva ao LID mesmo após reabrir.
    drop(bob);
    let mut bob = device("b.bin", 4);
    let (_, enc) = alice.encrypt_for("bob", None, &text("três")).unwrap();
    let events = bob.handle_message(&message("M3", enc, None)).unwrap();
    assert!(
        matches!(&events[..], [ferrux::device::Event::Message { .. }]),
        "{events:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
