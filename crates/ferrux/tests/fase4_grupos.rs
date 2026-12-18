//! Mensagens de grupo de ponta a ponta entre três `Device` Ferrux, só local:
//! distribuição da Sender Key pela sessão 1:1, `skmsg`, `phash`, reinício.

use std::path::PathBuf;

use ferrux::device::{Device, DeviceState, Event};
use ferrux::message::{
    EncKind, MessageContent, TextContext, group_message_stanza, participant_hash,
};
use ferrux::store::EncryptedStore;
use ferrux::{AttrValue, Content, Jid, KeyPair, Node, decode_node, encode_node};

const GROUP: &str = "120363000000000001@g.us";

fn device(user: &str, device: u8, domain_type: u8) -> Jid {
    Jid::Device {
        user: user.into(),
        domain_type,
        device,
    }
}

fn dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ferrux-grupos-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn open(dir: &std::path::Path, name: &str, seed: u8) -> Device {
    Device::open(EncryptedStore::new(dir.join(name), &[seed; 32]), || {
        DeviceState::new(
            u32::from(seed),
            KeyPair::generate(),
            KeyPair::generate(),
            &[seed; 64],
        )
    })
    .unwrap()
}

fn text(body: &str) -> MessageContent {
    MessageContent::Text {
        text: body.into(),
        context: TextContext::default(),
    }
}

fn group_jid() -> Jid {
    Jid::Pair {
        user: Some("120363000000000001".into()),
        server: "g.us".into(),
    }
}

/// O que o servidor entrega a um participante: `from` = grupo, `participant`
/// = remetente, o `enc` 1:1 dele (se houver) e o `skmsg`.
fn delivery(sent: &Node, sender: &Jid, recipient: &Jid) -> Node {
    let Content::Nodes(children) = &sent.content else {
        panic!()
    };
    let mut encs = Vec::new();
    for child in children {
        if child.tag == "participants" {
            let Content::Nodes(tos) = &child.content else {
                panic!()
            };
            for to in tos
                .iter()
                .filter(|t| t.attr("jid") == Some(&AttrValue::Jid(recipient.clone())))
            {
                let Content::Nodes(enc) = &to.content else {
                    panic!()
                };
                encs.extend(enc.iter().cloned());
            }
        } else if child.tag == "enc" {
            encs.push(child.clone());
        }
    }
    let node = Node {
        tag: "message".into(),
        attrs: vec![
            ("from".into(), AttrValue::Jid(group_jid())),
            ("id".into(), sent.attr("id").unwrap().clone()),
            ("participant".into(), AttrValue::Jid(sender.clone())),
            ("type".into(), AttrValue::Text("text".into())),
        ],
        content: Content::Nodes(encs),
    };
    decode_node(&encode_node(&node).unwrap()).unwrap()
}

fn texts(events: &[Event]) -> Vec<(String, String)> {
    events
        .iter()
        .map(|e| match e {
            Event::Message {
                chat,
                content: MessageContent::Text { text, .. },
                ..
            } => (chat.clone(), text.clone()),
            other => panic!("evento inesperado: {other:?}"),
        })
        .collect()
}

#[test]
fn phash_igual_ao_whatsmeow() {
    // Valor de participantListHashV2 (fixtures/geradores/whatsmeow_phash_vector_test.go).
    let devices = [
        device("5511900000002", 0, 0),
        device("5511900000002", 3, 0),
        device("5511900000003", 0, 0),
        device("123456", 2, 0x01),
        device("777", 99, 0x80),
    ];
    assert_eq!(participant_hash(&devices), "2:BFSST9pI");
}

#[test]
fn grupo_com_tres_dispositivos_fora_de_ordem_e_reinicio() {
    let dir = dir();
    let (alice_jid, bob_jid, carol_jid) = (
        device("5511900000001", 0, 0),
        device("5511900000002", 0, 0),
        device("5511900000003", 0, 0),
    );
    let mut alice = open(&dir, "alice.bin", 1);
    let mut bob = open(&dir, "bob.bin", 2);
    let mut carol = open(&dir, "carol.bin", 3);
    let recipients = vec![
        (bob_jid.to_string(), Some(bob.state().bundle(None))),
        (carol_jid.to_string(), Some(carol.state().bundle(None))),
    ];

    let mut sent = Vec::new();
    for (i, body) in ["olá grupo", "segunda", "terceira"].iter().enumerate() {
        let out = alice
            .encrypt_for_group(GROUP, &recipients, &text(body))
            .unwrap();
        assert_eq!(out.per_device.len(), 2);
        // Sem resposta dos destinatários, a sessão continua mandando pkmsg (Signal).
        assert!(
            out.per_device
                .iter()
                .all(|(_, kind, _)| *kind == EncKind::PreKey)
        );
        let per_device = out
            .per_device
            .into_iter()
            .map(|(address, _, node)| {
                (
                    if address == bob_jid.to_string() {
                        bob_jid.clone()
                    } else {
                        carol_jid.clone()
                    },
                    node,
                )
            })
            .collect();
        let node = group_message_stanza(
            &format!("3EB0G{i}"),
            group_jid(),
            "text",
            None,
            per_device,
            out.sender_key_message,
            None,
        );
        assert!(matches!(node.attr("phash"), Some(AttrValue::Text(p)) if p.starts_with("2:")));
        sent.push(node);
    }

    // Bob recebe em ordem; Carol recebe 3, 1, 2.
    let mut bob_seen = Vec::new();
    for node in &sent {
        bob_seen.extend(texts(
            &bob.handle_message(&delivery(node, &alice_jid, &bob_jid))
                .unwrap(),
        ));
    }
    let mut carol_seen = Vec::new();
    for i in [2, 0, 1] {
        carol_seen.extend(texts(
            &carol
                .handle_message(&delivery(&sent[i], &alice_jid, &carol_jid))
                .unwrap(),
        ));
    }
    let chat = |t: &str| (group_jid().to_string(), t.to_owned());
    assert_eq!(
        bob_seen,
        [chat("olá grupo"), chat("segunda"), chat("terceira")]
    );
    assert_eq!(
        carol_seen,
        [chat("terceira"), chat("olá grupo"), chat("segunda")]
    );

    // Reinício de Bob: a Sender Key de Alice volta do disco.
    drop(bob);
    let mut bob = open(&dir, "bob.bin", 2);
    assert!(
        bob.handle_message(&delivery(&sent[1], &alice_jid, &bob_jid))
            .unwrap()
            .is_empty(),
        "duplicata"
    );
    let out = alice
        .encrypt_for_group(GROUP, &recipients, &text("depois do reinício"))
        .unwrap();
    // Só o skmsg, sem o enc 1:1: a Sender Key já guardada basta.
    let only_skmsg = group_message_stanza(
        "3EB0G9",
        group_jid(),
        "text",
        None,
        vec![],
        out.sender_key_message,
        None,
    );
    assert_eq!(
        texts(
            &bob.handle_message(&delivery(&only_skmsg, &alice_jid, &bob_jid))
                .unwrap()
        ),
        [chat("depois do reinício")]
    );

    // Um participante sem a Sender Key não decifra e o estado não muda.
    let mut dave = open(&dir, "dave.bin", 4);
    let before = dave.state().to_bytes();
    let events = dave
        .handle_message(&delivery(
            &only_skmsg,
            &alice_jid,
            &device("5511900000004", 0, 0),
        ))
        .unwrap();
    assert!(matches!(events.as_slice(), [Event::Undecryptable { .. }]));
    assert_eq!(dave.state().to_bytes(), before);
    let _ = std::fs::remove_dir_all(&dir);
}
