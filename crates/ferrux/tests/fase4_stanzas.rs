//! IDs, stanza `message` de saída, leitura do nó recebido, recibos e estado
//! de entrega (formatos do whatsmeow `send.go` e `receipt.go`).

use ferrux::message::{
    DeliveryStatus, EncKind, ReceiptKind, message_id, message_stanza, parse_incoming,
    parse_receipt, read_receipt, receipt_for,
};
use ferrux::{AttrValue, Content, Jid, Node, decode_node, encode_node};

fn user(user: &str) -> Jid {
    Jid::Pair {
        user: Some(user.into()),
        server: "s.whatsapp.net".into(),
    }
}

fn device(user: &str, device: u8) -> Jid {
    Jid::Device {
        user: user.into(),
        domain_type: 0,
        device,
    }
}

fn wire(node: &Node) -> Node {
    decode_node(&encode_node(node).unwrap()).unwrap()
}

fn enc(kind: &str, bytes: &[u8]) -> Node {
    Node {
        tag: "enc".into(),
        attrs: vec![
            ("v".into(), AttrValue::Text("2".into())),
            ("type".into(), AttrValue::Text(kind.into())),
        ],
        content: Content::Bytes(bytes.to_vec()),
    }
}

#[test]
fn id_de_mensagem_igual_ao_algoritmo_do_whatsmeow() {
    // Valores calculados à parte com hashlib (Python) seguindo GenerateMessageID.
    let random: [u8; 16] = std::array::from_fn(|i| i as u8);
    assert_eq!(
        message_id(1_800_000_000, Some("5511999990000"), &random),
        "3EB0BE9D98B48B180C2249"
    );
    assert_eq!(
        message_id(1_800_000_000, None, &[0xAA; 16]),
        "3EB00B25B2F546BEC2BC61"
    );
}

#[test]
fn stanza_de_saida_com_um_enc_por_dispositivo() {
    let stanza = message_stanza(
        "3EB0AA",
        user("5511900000002"),
        "text",
        Some("1"),
        vec![
            (device("5511900000002", 0), enc("pkmsg", b"a")),
            (device("5511900000002", 3), enc("msg", b"b")),
        ],
        Some(b"identidade".to_vec()),
    );
    let received = wire(&stanza);
    assert_eq!(received, stanza);
    assert_eq!(received.attr("edit"), Some(&AttrValue::Text("1".into())));
    let Content::Nodes(children) = &received.content else {
        panic!()
    };
    assert_eq!(
        children.iter().map(|c| c.tag.as_str()).collect::<Vec<_>>(),
        ["participants", "device-identity"]
    );
    let Content::Nodes(to) = &children[0].content else {
        panic!()
    };
    assert_eq!(to.len(), 2);
    assert_eq!(
        to[1].attr("jid"),
        Some(&AttrValue::Jid(device("5511900000002", 3)))
    );
}

#[test]
fn mensagem_recebida_e_recibos() {
    let incoming = Node {
        tag: "message".into(),
        attrs: vec![
            (
                "from".into(),
                AttrValue::Jid(Jid::Pair {
                    user: Some("120363000000000000".into()),
                    server: "g.us".into(),
                }),
            ),
            ("id".into(), AttrValue::Text("3EB0XYZ".into())),
            ("type".into(), AttrValue::Text("text".into())),
            ("t".into(), AttrValue::Text("1800000000".into())),
            (
                "participant".into(),
                AttrValue::Jid(device("5511900000003", 2)),
            ),
        ],
        content: Content::Nodes(vec![enc("skmsg", b"grupo"), enc("bogus", b"x")]),
    };
    let parsed = parse_incoming(&wire(&incoming)).unwrap();
    assert_eq!(
        (parsed.id.as_str(), parsed.kind.as_str(), parsed.timestamp),
        ("3EB0XYZ", "text", Some(1_800_000_000))
    );
    assert_eq!(
        parsed.encrypted.len(),
        1,
        "enc de tipo desconhecido é ignorado"
    );
    assert_eq!(parsed.encrypted[0].kind, EncKind::SenderKey);
    assert!(!format!("{parsed:?}").contains("grupo"));

    // Recibo de entrega: sem type, para o from, repassando participant.
    let delivery = receipt_for(&incoming, "3EB0XYZ", &ReceiptKind::Delivered).unwrap();
    assert_eq!(delivery.attr("type"), None);
    assert_eq!(delivery.attr("to"), incoming.attr("from"));
    assert_eq!(delivery.attr("participant"), incoming.attr("participant"));
    assert_eq!(
        receipt_for(&incoming, "x", &ReceiptKind::Inactive)
            .unwrap()
            .attr("type"),
        Some(&AttrValue::Text("inactive".into()))
    );

    // Leitura de três mensagens: a primeira em id, as outras em <list>.
    let read = read_receipt(
        AttrValue::Jid(user("5511900000002")),
        &["A", "B", "C"],
        1_800_000_100,
        None,
        &ReceiptKind::Read,
    )
    .unwrap();
    let back = parse_receipt(&Node {
        attrs: [
            read.attrs.clone(),
            vec![("from".into(), AttrValue::Jid(user("5511900000002")))],
        ]
        .concat(),
        ..wire(&read)
    })
    .unwrap();
    assert_eq!(back.ids, ["A", "B", "C"]);
    assert_eq!(back.kind, ReceiptKind::Read);
    assert_eq!(back.timestamp, Some(1_800_000_100));
    assert!(
        read_receipt(
            AttrValue::Text("x".into()),
            &[],
            0,
            None,
            &ReceiptKind::Read
        )
        .is_none()
    );
}

#[test]
fn estado_de_entrega_so_avanca() {
    let mut status = DeliveryStatus::Sent;
    status = status.apply(&ReceiptKind::Read);
    assert_eq!(status, DeliveryStatus::Read);
    // Recibo de entrega atrasado não volta o estado.
    assert_eq!(status.apply(&ReceiptKind::Delivered), DeliveryStatus::Read);
    assert_eq!(status.apply(&ReceiptKind::Played), DeliveryStatus::Played);
    assert_eq!(
        DeliveryStatus::Pending.apply(&ReceiptKind::Retry),
        DeliveryStatus::Pending
    );
    assert_eq!(
        DeliveryStatus::Sent.apply(&ReceiptKind::Inactive),
        DeliveryStatus::Delivered
    );
}

#[test]
fn mensagem_para_os_proprios_dispositivos() {
    use ferrux::message::{MessageContent, unwrap_device_sent, wrap_device_sent};
    let inner = MessageContent::Text {
        text: "oi".into(),
        context: Default::default(),
    }
    .encode();
    let wrapped = wrap_device_sent("5511900000002@s.whatsapp.net", &inner);
    // Campo 31, tipo 2: chave 0xFA 0x01.
    assert_eq!(&wrapped[..2], [0xFA, 0x01]);
    let (destination, back) = unwrap_device_sent(&wrapped).unwrap();
    assert_eq!(destination, "5511900000002@s.whatsapp.net");
    assert_eq!(
        MessageContent::decode(&back),
        MessageContent::decode(&inner)
    );
    assert_eq!(unwrap_device_sent(&inner), None);
}

#[test]
fn descoberta_de_dispositivos_por_usync() {
    use ferrux::message::{device_query, parse_device_response};
    let query = device_query("q1", "sid1", &[user("5511900000002")]);
    assert_eq!(wire(&query), query);
    assert_eq!(query.attr("xmlns"), Some(&AttrValue::Text("usync".into())));

    let dev = |id: &str, hosted: bool| Node {
        tag: "device".into(),
        attrs: [
            vec![("id".into(), AttrValue::Text(id.into()))],
            if hosted {
                vec![("is_hosted".into(), AttrValue::Text("true".into()))]
            } else {
                vec![]
            },
        ]
        .concat(),
        content: Content::None,
    };
    let user_node = |jid: Jid, devices: Vec<Node>| Node {
        tag: "user".into(),
        attrs: vec![("jid".into(), AttrValue::Jid(jid))],
        content: Content::Nodes(vec![Node {
            tag: "devices".into(),
            attrs: vec![],
            content: Content::Nodes(vec![Node {
                tag: "device-list".into(),
                attrs: vec![],
                content: Content::Nodes(devices),
            }]),
        }]),
    };
    let lid = Jid::Pair {
        user: Some("123456".into()),
        server: "lid".into(),
    };
    let response = Node {
        tag: "iq".into(),
        attrs: vec![],
        content: Content::Nodes(vec![Node {
            tag: "usync".into(),
            attrs: vec![],
            content: Content::Nodes(vec![Node {
                tag: "list".into(),
                attrs: vec![],
                content: Content::Nodes(vec![
                    user_node(
                        user("5511900000002"),
                        vec![
                            dev("0", false),
                            dev("5", false),
                            dev("x", false),
                            dev("999", false),
                        ],
                    ),
                    user_node(lid, vec![dev("2", true)]),
                ]),
            }]),
        }]),
    };
    let devices = parse_device_response(&wire(&response));
    assert_eq!(
        devices,
        [
            device("5511900000002", 0),
            device("5511900000002", 5),
            Jid::Device {
                user: "123456".into(),
                domain_type: 0x81,
                device: 2
            },
        ]
    );
    assert_eq!(devices[2].to_string(), "123456:2@hosted.lid");
}
