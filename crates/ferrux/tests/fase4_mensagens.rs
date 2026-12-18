//! Texto e reação 1:1 de ponta a ponta entre dois clientes Ferrux, só local:
//! prekeys do nó `user`, `Message` Protobuf, padding, Signal, nó `enc`,
//! codificação binária e volta.

use ferrux::message::{
    EncKind, MessageContent, MessageKey, PaddingError, PreKeyError, Quote, TextContext, enc_node,
    pad, parse_enc, parse_prekey_bundle, unpad,
};
use ferrux::signal::{LocalIdentity, Session, sign_prekey};
use ferrux::{AttrValue, Content, KeyPair, Node, decode_node, encode_node};

fn leaf(tag: &str, bytes: &[u8]) -> Node {
    Node {
        tag: tag.into(),
        attrs: vec![],
        content: Content::Bytes(bytes.to_vec()),
    }
}

fn parent(tag: &str, children: Vec<Node>) -> Node {
    Node {
        tag: tag.into(),
        attrs: vec![],
        content: Content::Nodes(children),
    }
}

struct Device {
    local: LocalIdentity,
    signed: KeyPair,
    one_time: KeyPair,
}

impl Device {
    fn new(seed: u8, registration_id: u32) -> Self {
        Self {
            local: LocalIdentity {
                identity: KeyPair::from_secret_bytes([seed; 32]),
                registration_id,
            },
            signed: KeyPair::from_secret_bytes([seed + 1; 32]),
            one_time: KeyPair::from_secret_bytes([seed + 2; 32]),
        }
    }

    /// Nó `user` como o servidor devolve (whatsmeow `nodeToPreKeyBundle`).
    fn user_node(&self) -> Node {
        let signature = sign_prekey(&self.local.identity, self.signed.public(), &[0x42; 64]);
        parent(
            "user",
            vec![
                leaf("registration", &self.local.registration_id.to_be_bytes()),
                leaf("type", &[5]),
                leaf("identity", self.local.identity.public()),
                parent(
                    "skey",
                    vec![
                        leaf("id", &[0, 0, 1]),
                        leaf("value", self.signed.public()),
                        leaf("signature", &signature),
                    ],
                ),
                parent(
                    "key",
                    vec![
                        leaf("id", &[0, 1, 0x2C]),
                        leaf("value", self.one_time.public()),
                    ],
                ),
            ],
        )
    }
}

/// Monta a stanza, passa pelo codificador binário e devolve o `enc` lido do outro lado.
fn over_the_wire(to: &str, encrypted: &ferrux::signal::Encrypted) -> ferrux::message::EncPayload {
    let stanza = Node {
        tag: "message".into(),
        attrs: vec![
            ("to".into(), AttrValue::Text(to.into())),
            ("id".into(), AttrValue::Text("3EB0FERRUX".into())),
            ("type".into(), AttrValue::Text("text".into())),
        ],
        content: Content::Nodes(vec![enc_node(encrypted)]),
    };
    let received = decode_node(&encode_node(&stanza).unwrap()).unwrap();
    let Content::Nodes(children) = &received.content else {
        panic!("sem filhos")
    };
    parse_enc(&children[0]).unwrap()
}

#[test]
fn padding_como_no_whatsmeow() {
    for random in 0..=255u8 {
        let padded = pad(b"oi", random);
        let n = if random & 0x0F == 0 {
            15
        } else {
            random & 0x0F
        };
        assert_eq!(padded.len(), 2 + usize::from(n));
        assert_eq!(unpad(&padded, 2).unwrap(), b"oi");
    }
    assert_eq!(unpad(b"oi\x03\x03", 2), Err(PaddingError::Invalid));
    assert_eq!(unpad(b"oi\x00", 2), Err(PaddingError::Invalid));
    assert_eq!(unpad(b"\x05", 2), Err(PaddingError::Invalid));
    assert_eq!(unpad(b"", 2), Err(PaddingError::Empty));
    assert_eq!(unpad(b"sem padding", 3).unwrap(), b"sem padding");
}

#[test]
fn pacote_de_prekeys_do_no_user() {
    let bob = Device::new(10, 0x0A0B_0C0D);
    let bundle = parse_prekey_bundle(&bob.user_node()).unwrap();
    assert_eq!(bundle.registration_id, 0x0A0B_0C0D);
    assert_eq!(bundle.signed_pre_key_id, 1);
    assert_eq!(bundle.pre_key.map(|(id, _)| id), Some(300));
    assert_eq!(&bundle.identity_key, bob.local.identity.public());

    // Variante com os campos dentro de <keys>.
    let Content::Nodes(children) = bob.user_node().content else {
        unreachable!()
    };
    let nested = parent(
        "user",
        vec![children[0].clone(), parent("keys", children[1..].to_vec())],
    );
    assert_eq!(parse_prekey_bundle(&nested).unwrap(), bundle);

    let error = parent("user", vec![leaf("error", b"")]);
    assert_eq!(parse_prekey_bundle(&error), Err(PreKeyError::ServerError));
    let short = parent("user", vec![leaf("registration", &[1, 2, 3])]);
    assert_eq!(
        parse_prekey_bundle(&short),
        Err(PreKeyError::Invalid("registration"))
    );
}

#[test]
fn protobuf_com_os_numeros_de_campo_do_whatsapp() {
    // conversation = 1
    assert_eq!(
        MessageContent::Text {
            text: "oi".into(),
            context: Default::default(),
        }
        .encode(),
        [0x0A, 2, b'o', b'i']
    );
    // reactionMessage = 46 -> chave 0xF2 0x02; key = 1 { remoteJID 1, fromMe 2, ID 3 }, text = 2, ts = 4
    let reaction = MessageContent::Reaction {
        key: MessageKey {
            remote_jid: "a@s".into(),
            from_me: true,
            id: "X".into(),
            participant: None,
        },
        emoji: "👍".into(),
        timestamp_ms: 5,
    };
    let mut expected = vec![
        0xF2, 0x02, 20, 0x0A, 10, 0x0A, 3, b'a', b'@', b's', 0x10, 1, 0x1A, 1, b'X', 0x12, 4,
    ];
    expected.extend("👍".as_bytes());
    expected.extend([0x20, 5]);
    assert_eq!(reaction.encode(), expected);
    assert_eq!(MessageContent::decode(&expected), Some(reaction));
    assert_eq!(MessageContent::decode(&[0xFF]), None);
    assert_eq!(
        MessageContent::decode(&[]),
        Some(MessageContent::Unsupported)
    );
}

#[test]
fn texto_e_reacao_de_ponta_a_ponta_local() {
    let alice = Device::new(1, 111);
    let bob = Device::new(10, 222);
    let mut alice_session = Session::default();
    let bundle = parse_prekey_bundle(&bob.user_node()).unwrap();
    alice_session
        .initiate(
            &alice.local,
            &bundle,
            KeyPair::generate(),
            KeyPair::generate(),
        )
        .unwrap();

    let text = MessageContent::Text {
        text: "Olá @bob, veja isto 😀".into(),
        context: TextContext {
            mentions: vec!["5511900000002@s.whatsapp.net".into()],
            quote: Some(Quote {
                stanza_id: "3EB0ANTIGA".into(),
                participant: "5511900000002@s.whatsapp.net".into(),
                text: "anterior".into(),
            }),
            forwarding_score: 2,
            expiration: 604_800,
        },
    };
    let encrypted = alice_session.encrypt(&pad(&text.encode(), 7)).unwrap();
    let payload = over_the_wire("5511900000002@s.whatsapp.net", &encrypted);
    assert_eq!(payload.kind, EncKind::PreKey);

    let mut bob_session = Session::default();
    let decrypted = bob_session
        .decrypt_prekey_message(
            &payload.ciphertext,
            &bob.local,
            |id| (id == 1).then(|| bob.signed.clone()),
            |id| (id == 300).then(|| bob.one_time.clone()),
            |identity| identity == alice.local.identity.public(),
            &mut KeyPair::generate,
        )
        .unwrap();
    assert_eq!(decrypted.used_pre_key, Some(300));
    let received =
        MessageContent::decode(unpad(&decrypted.plaintext, payload.version).unwrap()).unwrap();
    assert_eq!(received, text);

    let reaction = MessageContent::Reaction {
        key: MessageKey {
            remote_jid: "5511900000001@s.whatsapp.net".into(),
            from_me: false,
            id: "3EB0FERRUX".into(),
            participant: None,
        },
        emoji: "❤️".into(),
        timestamp_ms: 1_800_000_000_000,
    };
    let reply = bob_session.encrypt(&pad(&reaction.encode(), 0)).unwrap();
    let payload = over_the_wire("5511900000001@s.whatsapp.net", &reply);
    assert_eq!(payload.kind, EncKind::Whisper);
    let plain = alice_session
        .decrypt_message(&payload.ciphertext, &mut KeyPair::generate)
        .unwrap();
    assert_eq!(
        MessageContent::decode(unpad(&plain, payload.version).unwrap()),
        Some(reaction)
    );
    assert!(!format!("{text:?}").contains("Olá"));
}
