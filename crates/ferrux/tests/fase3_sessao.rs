//! Laço da sessão conectada com um canal de nós roteirizado e tempo pausado:
//! confirmações, ping, keepalive, fim por erro do servidor, desligamento e
//! falha de gravação sem confirmação.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ferrux::client::{
    ClientEvent, ConnectionError, KEEPALIVE_INTERVAL, NodeStream, SessionEnd, SessionError,
    run_session,
};
use ferrux::device::{Device, DeviceState, Event};
use ferrux::message::{MessageContent, ReceiptKind, TextContext};
use ferrux::reconnect::Disconnect;
use ferrux::store::EncryptedStore;
use ferrux::{AttrValue, Content, Jid, KeyPair, Node};

#[derive(Default)]
struct Scripted {
    incoming: VecDeque<Node>,
    sent: Vec<Node>,
    answer_keepalive: bool,
    /// Responde `ack` a mensagens e `result` a IQs, menos aos ids `mudo*`.
    answer_requests: bool,
}

impl NodeStream for Scripted {
    async fn send_node(&mut self, node: &Node) -> Result<(), ConnectionError> {
        if self.answer_keepalive && node.attr("xmlns") == Some(&text("w:p")) {
            self.incoming.push_back(node_with(
                "iq",
                &[
                    ("id", node.attr("id").unwrap().clone()),
                    ("type", text("result")),
                ],
            ));
        }
        if self.answer_requests
            && node.attr("xmlns") != Some(&text("w:p"))
            && let Some(AttrValue::Text(id)) = node.attr("id")
            && !id.starts_with("mudo")
        {
            let answer = match node.tag.as_str() {
                "message" => node_with("ack", &[("class", text("message")), ("id", text(id))]),
                _ => node_with("iq", &[("id", text(id)), ("type", text("result"))]),
            };
            self.incoming.push_back(answer);
        }
        self.sent.push(node.clone());
        Ok(())
    }

    async fn recv_node(&mut self) -> Result<Node, ConnectionError> {
        match self.incoming.pop_front() {
            Some(node) => Ok(node),
            None => std::future::pending().await,
        }
    }
}

fn text(value: &str) -> AttrValue {
    AttrValue::Text(value.into())
}

fn node_with(tag: &str, attrs: &[(&str, AttrValue)]) -> Node {
    Node {
        tag: tag.into(),
        attrs: attrs
            .iter()
            .map(|(k, v)| ((*k).into(), v.clone()))
            .collect(),
        content: Content::None,
    }
}

fn jid(user: &str) -> Jid {
    Jid::Pair {
        user: Some(user.into()),
        server: "s.whatsapp.net".into(),
    }
}

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ferrux-sessao-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn open(path: &Path, seed: u8) -> Device {
    Device::open(EncryptedStore::new(path, &[seed; 32]), || {
        DeviceState::new(
            u32::from(seed),
            KeyPair::generate(),
            KeyPair::generate(),
            &[seed; 64],
        )
    })
    .unwrap()
}

/// Mensagem de Alice para Bob, já cifrada.
fn message_from_alice(alice: &mut Device, bob: &Device, id: &str, body: &str) -> Node {
    let content = MessageContent::Text {
        text: body.into(),
        context: TextContext::default(),
    };
    let (_, enc) = alice
        .encrypt_for(
            &jid("5511900000002").to_string(),
            Some(&bob.state().bundle(None)),
            &content,
        )
        .unwrap();
    Node {
        tag: "message".into(),
        attrs: vec![
            ("from".into(), AttrValue::Jid(jid("5511900000001"))),
            ("id".into(), text(id)),
            ("type".into(), text("text")),
        ],
        content: Content::Nodes(vec![enc]),
    }
}

async fn run(
    stream: &mut Scripted,
    device: &mut Device,
    stop_after: Duration,
) -> (Result<SessionEnd, SessionError>, Vec<ClientEvent>) {
    let mut events = Vec::new();
    let end = run_session(
        stream,
        device,
        KEEPALIVE_INTERVAL,
        &mut |e| events.push(e),
        tokio::time::sleep(stop_after),
    )
    .await;
    (end, events)
}

#[tokio::test(start_paused = true)]
async fn confirma_responde_ping_e_desliga() {
    let dir = dir("fluxo");
    let mut alice = open(&dir.join("a.bin"), 1);
    let mut bob = open(&dir.join("b.bin"), 2);
    let message = message_from_alice(&mut alice, &bob, "3EB0S1", "oi");
    let mut stream = Scripted::default();
    stream.incoming.extend([
        node_with("success", &[]),
        message.clone(),
        message.clone(),
        node_with(
            "receipt",
            &[
                ("from", AttrValue::Jid(jid("5511900000001"))),
                ("id", text("3EB0OUT")),
                ("type", text("read")),
            ],
        ),
        node_with(
            "iq",
            &[
                (
                    "from",
                    AttrValue::Jid(Jid::Pair {
                        user: None,
                        server: "s.whatsapp.net".into(),
                    }),
                ),
                ("id", text("p1")),
                ("type", text("get")),
                ("xmlns", text("urn:xmpp:ping")),
            ],
        ),
        node_with(
            "notification",
            &[
                ("from", AttrValue::Jid(jid("5511900000001"))),
                ("id", text("n1")),
                ("type", text("devices")),
            ],
        ),
    ]);

    let (end, events) = run(&mut stream, &mut bob, Duration::from_secs(1)).await;
    assert_eq!(end.unwrap(), SessionEnd::Shutdown);
    assert_eq!(events.len(), 3, "Connected, a mensagem uma vez e o recibo");
    assert_eq!(events[0], ClientEvent::Connected);
    assert!(
        matches!(&events[1], ClientEvent::Device(Event::Message { content: MessageContent::Text { text, .. }, .. }) if text == "oi")
    );
    assert!(
        matches!(&events[2], ClientEvent::Receipt(r) if r.kind == ReceiptKind::Read && r.ids == ["3EB0OUT"])
    );

    let tags: Vec<(&str, Option<&AttrValue>)> = stream
        .sent
        .iter()
        .map(|n| (n.tag.as_str(), n.attr("class").or(n.attr("type"))))
        .collect();
    assert_eq!(
        tags,
        [
            ("receipt", None),
            ("receipt", None),
            ("ack", Some(&text("receipt"))),
            ("iq", Some(&text("result"))),
            ("ack", Some(&text("notification"))),
        ]
    );
    assert_eq!(stream.sent[0].attr("id"), Some(&text("3EB0S1")));
    assert_eq!(stream.sent[2].attr("type"), Some(&text("read")));
    assert_eq!(stream.sent[3].attr("id"), Some(&text("p1")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(start_paused = true)]
async fn keepalive_com_e_sem_resposta() {
    let dir = dir("keepalive");
    let mut bob = open(&dir.join("b.bin"), 2);

    let mut answered = Scripted {
        answer_keepalive: true,
        ..Default::default()
    };
    let (end, _) = run(&mut answered, &mut bob, Duration::from_secs(101)).await;
    assert_eq!(end.unwrap(), SessionEnd::Shutdown);
    assert_eq!(answered.sent.len(), 5, "um keepalive a cada 20 s");

    let mut silent = Scripted::default();
    let started = tokio::time::Instant::now();
    let (end, _) = run(&mut silent, &mut bob, Duration::from_secs(3600)).await;
    assert_eq!(end.unwrap(), SessionEnd::KeepaliveTimeout);
    assert_eq!(started.elapsed(), Duration::from_secs(40));
    assert_eq!(silent.sent.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(start_paused = true)]
async fn termina_por_erro_do_servidor() {
    let dir = dir("erro");
    let mut bob = open(&dir.join("b.bin"), 2);
    for (node, expected) in [
        (
            node_with("stream:error", &[("code", text("515"))]),
            Disconnect::RestartNow,
        ),
        (
            node_with("failure", &[("reason", text("401"))]),
            Disconnect::LoggedOut,
        ),
        (node_with("xmlstreamend", &[]), Disconnect::Retry),
    ] {
        let mut stream = Scripted::default();
        stream.incoming.push_back(node);
        let (end, _) = run(&mut stream, &mut bob, Duration::from_secs(3600)).await;
        assert_eq!(end.unwrap(), SessionEnd::Disconnected(expected));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(start_paused = true)]
async fn falha_de_gravacao_nao_confirma_e_falha_de_decifra_so_recebe_ack() {
    let dir = dir("gravacao");
    let mut alice = open(&dir.join("a.bin"), 1);
    let bob_dir = dir.join("bob");
    std::fs::create_dir_all(&bob_dir).unwrap();
    let mut bob = open(&bob_dir.join("b.bin"), 2);
    let message = message_from_alice(&mut alice, &bob, "3EB0S2", "guardar");

    std::fs::remove_dir_all(&bob_dir).unwrap();
    let mut stream = Scripted::default();
    stream.incoming.push_back(message.clone());
    let (end, events) = run(&mut stream, &mut bob, Duration::from_secs(1)).await;
    assert!(matches!(end, Err(SessionError::Device(_))));
    assert!(
        events.is_empty() && stream.sent.is_empty(),
        "nada confirmado nem entregue"
    );

    // Mensagem que não decifra: evento de falha, pedido de reenvio e ack.
    std::fs::create_dir_all(&bob_dir).unwrap();
    let mut broken = message;
    if let Content::Nodes(children) = &mut broken.content
        && let Content::Bytes(bytes) = &mut children[0].content
    {
        let n = bytes.len();
        bytes[n - 9] ^= 1;
    }
    let mut stream = Scripted::default();
    stream.incoming.push_back(broken);
    let (end, events) = run(&mut stream, &mut bob, Duration::from_secs(1)).await;
    assert_eq!(end.unwrap(), SessionEnd::Shutdown);
    assert!(matches!(
        events.as_slice(),
        [ClientEvent::Device(Event::Undecryptable { .. })]
    ));
    assert_eq!(stream.sent[0].tag, "receipt");
    assert_eq!(stream.sent[0].attr("type"), Some(&text("retry")));
    assert_eq!(stream.sent[1].tag, "ack");
    assert_eq!(stream.sent[1].attr("class"), Some(&text("message")));
    let _ = std::fs::remove_dir_all(&dir);
}

fn children(node: &Node) -> &[Node] {
    match &node.content {
        Content::Nodes(c) => c,
        _ => &[],
    }
}

/// Mensagem de Alice com o texto cifrado corrompido.
fn broken_from_alice(alice: &mut Device, bob: &Device, id: &str, count: Option<&str>) -> Node {
    let mut node = message_from_alice(alice, bob, id, "x");
    let Content::Nodes(enc) = &mut node.content else {
        panic!()
    };
    if let Content::Bytes(bytes) = &mut enc[0].content {
        let n = bytes.len();
        bytes[n - 9] ^= 1;
    }
    if let Some(count) = count {
        enc[0].attrs.push(("count".into(), text(count)));
    }
    node
}

#[tokio::test(start_paused = true)]
async fn retentativa_conta_anexa_chaves_e_para_na_quinta() {
    let dir = dir("retry");
    let mut alice = open(&dir.join("a.bin"), 1);
    let mut bob = open(&dir.join("b.bin"), 2);
    let broken = broken_from_alice(&mut alice, &bob, "3EB0R1", None);

    // Sem a conta guardada, a segunda tentativa vai sem chaves.
    let mut stream = Scripted::default();
    stream.incoming.extend([broken.clone(), broken.clone()]);
    run(&mut stream, &mut bob, Duration::from_secs(1))
        .await
        .0
        .unwrap();
    let retries: Vec<&Node> = stream.sent.iter().filter(|n| n.tag == "receipt").collect();
    assert_eq!(retries.len(), 2);
    let retry = &children(retries[0])[0];
    assert_eq!(
        (
            retry.tag.as_str(),
            retry.attr("count"),
            retry.attr("id"),
            retry.attr("v")
        ),
        (
            "retry",
            Some(&text("1")),
            Some(&text("3EB0R1")),
            Some(&text("1"))
        )
    );
    assert_eq!(
        children(retries[0])[1].content,
        Content::Bytes(2u32.to_be_bytes().to_vec()),
        "registration"
    );
    assert_eq!(children(retries[1]).len(), 2, "sem conta, sem bloco keys");

    // Com a conta: a partir da segunda tentativa vão as chaves; na quinta, só ack.
    bob.set_account(vec![7; 40]).unwrap();
    let pre_keys_before = bob.state().pre_key_count();
    let mut stream = Scripted::default();
    stream
        .incoming
        .extend(std::iter::repeat_n(broken.clone(), 5));
    run(&mut stream, &mut bob, Duration::from_secs(1))
        .await
        .0
        .unwrap();
    let receipts: Vec<&Node> = stream.sent.iter().filter(|n| n.tag == "receipt").collect();
    assert_eq!(receipts.len(), 4, "a quinta falha não pede reenvio");
    assert_eq!(stream.sent.iter().filter(|n| n.tag == "ack").count(), 5);
    assert_eq!(children(receipts[0]).len(), 2);
    let keys = &children(receipts[1])[2];
    let tags: Vec<&str> = children(keys).iter().map(|n| n.tag.as_str()).collect();
    assert_eq!(tags, ["type", "identity", "key", "skey", "device-identity"]);
    assert_eq!(children(keys)[0].content, Content::Bytes(vec![5]));
    assert_eq!(children(keys)[4].content, Content::Bytes(vec![7; 40]));
    let skey: Vec<&str> = children(&children(keys)[3])
        .iter()
        .map(|n| n.tag.as_str())
        .collect();
    assert_eq!(skey, ["id", "value", "signature"]);
    assert!(
        matches!(&children(&children(keys)[2])[0].content, Content::Bytes(id) if id.len() == 3)
    );
    assert_eq!(
        bob.state().pre_key_count(),
        pre_keys_before + 3,
        "uma prekey gravada por retentativa com chaves"
    );

    // `count` do reenvio do remetente continua a contagem.
    let resent = broken_from_alice(&mut alice, &bob, "3EB0R2", Some("2"));
    let mut stream = Scripted::default();
    stream.incoming.push_back(resent);
    run(&mut stream, &mut bob, Duration::from_secs(1))
        .await
        .0
        .unwrap();
    assert_eq!(children(&stream.sent[0])[0].attr("count"), Some(&text("3")));
    drop(bob);
    let reopened = open(&dir.join("b.bin"), 2);
    assert_eq!(
        reopened.state().account(),
        Some(&[7u8; 40][..]),
        "conta gravada"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(start_paused = true)]
async fn presenca_e_digitacao_viram_eventos_sem_ack() {
    let dir = dir("presenca");
    let mut bob = open(&dir.join("b.bin"), 2);
    let mut stream = Scripted::default();
    stream.incoming.extend([
        node_with(
            "presence",
            &[
                ("from", AttrValue::Jid(jid("5511900000001"))),
                ("type", text("unavailable")),
                ("last", text("deny")),
            ],
        ),
        Node {
            tag: "chatstate".into(),
            attrs: vec![("from".into(), AttrValue::Jid(jid("5511900000001")))],
            content: Content::Nodes(vec![node_with("composing", &[])]),
        },
    ]);
    let (end, events) = run(&mut stream, &mut bob, Duration::from_secs(1)).await;
    assert_eq!(end.unwrap(), SessionEnd::Shutdown);
    assert!(
        matches!(&events[0], ClientEvent::Presence(p) if !p.available && p.last_seen.is_none())
    );
    assert!(
        matches!(&events[1], ClientEvent::ChatState(c) if c.state == ferrux::presence::ChatState::Composing { audio: false })
    );
    assert!(stream.sent.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(start_paused = true)]
async fn aviso_de_grupo_vira_evento_e_recebe_ack() {
    let dir = dir("grupo");
    let mut bob = open(&dir.join("b.bin"), 2);
    let group = Jid::Pair {
        user: Some("120363000000000001".into()),
        server: "g.us".into(),
    };
    let mut stream = Scripted::default();
    stream.incoming.push_back(Node {
        tag: "notification".into(),
        attrs: vec![
            ("from".into(), AttrValue::Jid(group)),
            ("id".into(), text("n9")),
            ("type".into(), text("w:gp2")),
            ("t".into(), text("1700000000")),
        ],
        content: Content::Nodes(vec![node_with("locked", &[])]),
    });
    let (end, events) = run(&mut stream, &mut bob, Duration::from_secs(1)).await;
    assert_eq!(end.unwrap(), SessionEnd::Shutdown);
    assert!(
        matches!(&events[..], [ClientEvent::Group(ferrux::group::GroupNotification::Changed { changes, .. })] if changes == &[ferrux::group::GroupChangeKind::Locked(true)])
    );
    assert_eq!((stream.sent.len(), stream.sent[0].tag.as_str()), (1, "ack"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// O servidor entrega a Alice o recibo que Bob mandou: `to` vira `from`.
fn delivered_to_alice(mut receipt: Node, from: &Jid) -> Node {
    receipt.attrs.retain(|(k, _)| k != "to");
    receipt
        .attrs
        .push(("from".into(), AttrValue::Jid(from.clone())));
    receipt
}

#[tokio::test(start_paused = true)]
async fn pedido_de_reenvio_reabre_a_sessao_e_reenvia() {
    use ferrux::message::retry_receipt;
    let dir = dir("reenvio");
    let mut alice = open(&dir.join("a.bin"), 1);
    let bob = open(&dir.join("b.bin"), 2);
    let mut original = message_from_alice(&mut alice, &bob, "3EB0R1", "oi");
    original.attrs.push(("t".into(), text("1700000000")));
    let content = MessageContent::Text {
        text: "oi".into(),
        context: TextContext::default(),
    };
    alice.remember_sent(&jid("5511900000002"), "3EB0R1", content.clone());
    alice.set_account(vec![7; 8]).unwrap();

    // Bob perdeu a sessão: um aparelho novo pede o reenvio com as suas chaves.
    let mut bob = open(&dir.join("b2.bin"), 5);
    bob.set_account(vec![9; 8]).unwrap();
    let keys = bob.retry_keys().unwrap().unwrap();
    let registration = bob.state().local().registration_id;
    let receipt = retry_receipt(&original, 2, registration, Some(&keys)).unwrap();
    let unknown = {
        let mut other = original.clone();
        other.attrs.retain(|(k, _)| k != "id");
        other.attrs.push(("id".into(), text("DESCONHECIDA")));
        retry_receipt(&other, 1, registration, None).unwrap()
    };
    let mut stream = Scripted::default();
    stream
        .incoming
        .push_back(delivered_to_alice(receipt, &jid("5511900000002")));
    stream
        .incoming
        .push_back(delivered_to_alice(unknown, &jid("5511900000002")));
    let (end, _) = run(&mut stream, &mut alice, Duration::from_secs(1)).await;
    assert_eq!(end.unwrap(), SessionEnd::Shutdown);
    let tags: Vec<&str> = stream.sent.iter().map(|n| n.tag.as_str()).collect();
    assert_eq!(
        tags,
        ["message", "ack", "ack"],
        "mensagem desconhecida só recebe ack"
    );

    let resend = &stream.sent[0];
    assert_eq!(resend.attr("id"), Some(&text("3EB0R1")));
    assert_eq!(resend.attr("device_fanout"), Some(&text("false")));
    let Content::Nodes(children) = &resend.content else {
        panic!()
    };
    assert_eq!(children[0].attr("type"), Some(&text("pkmsg")));
    assert_eq!(children[0].attr("count"), Some(&text("2")));
    assert_eq!(children[1].tag, "device-identity");

    // O aparelho novo de Bob decifra o reenvio.
    let mut delivered = resend.clone();
    delivered.attrs.retain(|(k, _)| k != "to");
    delivered
        .attrs
        .push(("from".into(), AttrValue::Jid(jid("5511900000001"))));
    let events = bob.handle_message(&delivered).unwrap();
    assert!(
        matches!(&events[..], [Event::Message { content, .. }] if *content == MessageContent::Text { text: "oi".into(), context: TextContext::default() }),
        "{events:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reenvio_respeita_limite_de_pedidos_e_de_memoria() {
    use ferrux::message::retry_receipt;
    let dir = dir("reenvio-limites");
    let mut alice = open(&dir.join("a.bin"), 1);
    let bob = open(&dir.join("b.bin"), 2);
    let bob_jid = jid("5511900000002");
    let content = MessageContent::Text {
        text: "oi".into(),
        context: TextContext::default(),
    };
    let mut original = message_from_alice(&mut alice, &bob, "M0", "oi");
    original.attrs.push(("t".into(), text("1700000000")));
    let receipt_for_id = |id: &str| {
        let mut message = original.clone();
        message.attrs.retain(|(k, _)| k != "id");
        message.attrs.push(("id".into(), text(id)));
        delivered_to_alice(retry_receipt(&message, 1, 2, None).unwrap(), &bob_jid)
    };

    alice.remember_sent(&bob_jid, "M0", content.clone());
    let answered = (0..12)
        .filter(|_| {
            alice
                .resend_for_retry(&receipt_for_id("M0"))
                .unwrap()
                .is_some()
        })
        .count();
    assert_eq!(answered, 9, "do 10º pedido em diante, nada é reenviado");

    alice.remember_sent(&bob_jid, "E0", content.clone());
    for i in 1..=256 {
        alice.remember_sent(&bob_jid, &format!("N{i}"), content.clone());
    }
    assert!(
        alice
            .resend_for_retry(&receipt_for_id("M0"))
            .unwrap()
            .is_none(),
        "M0 saiu da memória"
    );
    assert!(
        alice
            .resend_for_retry(&receipt_for_id("N1"))
            .unwrap()
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(start_paused = true)]
async fn reenvio_sem_chaves_e_sem_sessao_busca_prekeys() {
    use ferrux::message::retry_receipt;
    let dir = dir("reenvio-prekeys");
    let mut alice = open(&dir.join("a.bin"), 1);
    let carol_jid = jid("5511900000003");
    let mut original =
        message_from_alice(&mut alice, &open(&dir.join("b.bin"), 2), "3EB0P1", "olá");
    original.attrs.push(("t".into(), text("1700000000")));
    let content = MessageContent::Text {
        text: "olá".into(),
        context: TextContext::default(),
    };
    alice.remember_sent(&carol_jid, "3EB0P1", content.clone());

    // Carol pede o reenvio sem `keys`, e Alice não tem sessão com ela.
    let mut carol = open(&dir.join("c.bin"), 6);
    carol.set_account(vec![6; 8]).unwrap();
    let registration = carol.state().local().registration_id;
    let receipt = delivered_to_alice(
        retry_receipt(&original, 1, registration, None).unwrap(),
        &carol_jid,
    );
    // Resposta ao IQ de prekeys: `<list><user jid>` com `registration` e `keys`.
    let keys = carol.retry_keys().unwrap().unwrap();
    let Content::Nodes(blocks) = retry_receipt(&original, 2, registration, Some(&keys))
        .unwrap()
        .content
    else {
        panic!()
    };
    let user = Node {
        tag: "user".into(),
        attrs: vec![("jid".into(), AttrValue::Jid(carol_jid.clone()))],
        content: Content::Nodes(blocks.into_iter().filter(|n| n.tag != "retry").collect()),
    };
    let response = Node {
        tag: "iq".into(),
        attrs: vec![
            ("id".into(), text("ferrux-prekeys-1")),
            ("type".into(), text("result")),
        ],
        content: Content::Nodes(vec![Node {
            tag: "list".into(),
            attrs: vec![],
            content: Content::Nodes(vec![user]),
        }]),
    };
    let mut stream = Scripted::default();
    stream.incoming.extend([receipt, response]);
    let (end, _) = run(&mut stream, &mut alice, Duration::from_secs(1)).await;
    assert_eq!(end.unwrap(), SessionEnd::Shutdown);
    let tags: Vec<&str> = stream.sent.iter().map(|n| n.tag.as_str()).collect();
    assert_eq!(tags, ["iq", "ack", "message"]);
    assert_eq!(stream.sent[0].attr("xmlns"), Some(&text("encrypt")));

    let mut delivered = stream.sent[2].clone();
    delivered.attrs.retain(|(k, _)| k != "to");
    delivered
        .attrs
        .push(("from".into(), AttrValue::Jid(jid("5511900000001"))));
    let events = carol.handle_message(&delivered).unwrap();
    assert!(
        matches!(&events[..], [Event::Message { content: c, .. }] if *c == content),
        "{events:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn segunda_tentativa_recria_a_sessao_uma_vez_por_hora() {
    use ferrux::device::DeviceError;
    use ferrux::message::retry_receipt;
    let dir = dir("reenvio-recria");
    let mut alice = open(&dir.join("a.bin"), 1);
    let bob = open(&dir.join("b.bin"), 2);
    let bob_jid = jid("5511900000002");
    let mut original = message_from_alice(&mut alice, &bob, "R2", "oi");
    original.attrs.push(("t".into(), text("1700000000")));
    let content = MessageContent::Text {
        text: "oi".into(),
        context: TextContext::default(),
    };
    alice.remember_sent(&bob_jid, "R2", content);
    let receipt =
        |count| delivered_to_alice(retry_receipt(&original, count, 2, None).unwrap(), &bob_jid);

    assert!(
        alice.resend_for_retry(&receipt(1)).unwrap().is_some(),
        "1ª tentativa usa a sessão"
    );
    assert!(
        matches!(
            alice.resend_for_retry(&receipt(2)),
            Err(DeviceError::NoSession)
        ),
        "2ª pede prekeys"
    );
    assert!(
        alice.resend_for_retry(&receipt(3)).unwrap().is_some(),
        "na mesma hora, não recria de novo"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(start_paused = true)]
async fn sender_key_ausente_manda_chaves_na_primeira_retentativa() {
    let dir = dir("sem-sender-key");
    let mut bob = open(&dir.join("b.bin"), 2);
    bob.set_account(vec![2; 8]).unwrap();
    let group = Jid::Pair {
        user: Some("120363000000000009".into()),
        server: "g.us".into(),
    };
    let enc = |kind: &str| Node {
        tag: "enc".into(),
        attrs: vec![("v".into(), text("2")), ("type".into(), text(kind))],
        content: Content::Bytes(vec![1, 2, 3]),
    };
    let message = |id: &str, encs: Vec<Node>| Node {
        tag: "message".into(),
        attrs: vec![
            ("from".into(), AttrValue::Jid(group.clone())),
            ("participant".into(), AttrValue::Jid(jid("5511900000007"))),
            ("id".into(), text(id)),
            ("t".into(), text("1700000000")),
            ("type".into(), text("text")),
        ],
        content: Content::Nodes(encs),
    };
    let mut stream = Scripted::default();
    stream.incoming.extend([
        message("SK1", vec![enc("skmsg")]),
        message("SK2", vec![enc("pkmsg"), enc("skmsg")]),
    ]);
    let (end, events) = run(&mut stream, &mut bob, Duration::from_secs(1)).await;
    assert_eq!(end.unwrap(), SessionEnd::Shutdown);
    assert!(matches!(
        &events[0],
        ClientEvent::Device(Event::Undecryptable {
            reason: ferrux::device::UndecryptableReason::NoSenderKey,
            ..
        })
    ));
    let receipts: Vec<&Node> = stream.sent.iter().filter(|n| n.tag == "receipt").collect();
    let has_keys =
        |n: &Node| matches!(&n.content, Content::Nodes(c) if c.iter().any(|k| k.tag == "keys"));
    assert_eq!(receipts.len(), 2);
    assert!(
        has_keys(receipts[0]),
        "só skmsg sem Sender Key: chaves já na 1ª"
    );
    assert!(!has_keys(receipts[1]), "com pkmsg, a 1ª vai sem chaves");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Recibo de retentativa como o servidor entrega a Alice, com atributos trocados.
fn retry_from(original: &Node, requester: &mut Device, attrs: &[(&str, AttrValue)]) -> Node {
    use ferrux::message::retry_receipt;
    requester.set_account(vec![4; 8]).unwrap();
    let keys = requester.retry_keys().unwrap().unwrap();
    let registration = requester.state().local().registration_id;
    let mut receipt = retry_receipt(original, 2, registration, Some(&keys)).unwrap();
    receipt
        .attrs
        .retain(|(k, _)| !["to", "participant", "recipient"].contains(&k.as_str()));
    receipt
        .attrs
        .extend(attrs.iter().map(|(k, v)| ((*k).to_owned(), v.clone())));
    receipt
}

/// Troca `to` por `from` (e o restante pedido): o nó como o destinatário o recebe.
fn as_received(mut message: Node, attrs: &[(&str, AttrValue)]) -> Node {
    message
        .attrs
        .retain(|(k, _)| !["to", "participant", "recipient"].contains(&k.as_str()));
    message
        .attrs
        .extend(attrs.iter().map(|(k, v)| ((*k).to_owned(), v.clone())));
    message
}

#[test]
fn reenvio_em_grupo_leva_a_sender_key() {
    let dir = dir("reenvio-grupo");
    let mut alice = open(&dir.join("a.bin"), 1);
    let group = Jid::Pair {
        user: Some("120363000000000010".into()),
        server: "g.us".into(),
    };
    let alice_jid = jid("5511900000001");
    let bob_jid = jid("5511900000002");
    let text_of = |t: &str| MessageContent::Text {
        text: t.into(),
        context: TextContext::default(),
    };
    let original = Node {
        tag: "message".into(),
        attrs: vec![
            ("from".into(), AttrValue::Jid(group.clone())),
            ("participant".into(), AttrValue::Jid(alice_jid.clone())),
            ("id".into(), text("G1")),
            ("t".into(), text("1700000000")),
        ],
        content: Content::None,
    };
    alice.remember_sent(&group, "G1", text_of("bom dia"));

    // Bob, num aparelho que nunca recebeu a Sender Key, pede o reenvio.
    let mut bob = open(&dir.join("b.bin"), 7);
    let receipt = retry_from(
        &original,
        &mut bob,
        &[
            ("from", AttrValue::Jid(group.clone())),
            ("participant", AttrValue::Jid(bob_jid.clone())),
        ],
    );
    let resend = alice.resend_for_retry(&receipt).unwrap().expect("reenvio");
    assert_eq!(
        resend.attr("participant"),
        Some(&AttrValue::Jid(bob_jid.clone()))
    );
    assert_eq!(
        resend.attr("device_fanout"),
        None,
        "grupo não leva device_fanout"
    );
    let received = as_received(
        resend,
        &[
            ("from", AttrValue::Jid(group.clone())),
            ("participant", AttrValue::Jid(alice_jid.clone())),
        ],
    );
    let events = bob.handle_message(&received).unwrap();
    assert!(
        matches!(&events[..], [Event::Message { content, .. }] if *content == text_of("bom dia")),
        "{events:?}"
    );

    // Com a Sender Key recebida no reenvio, Bob lê o próximo `skmsg` de Alice.
    let next = alice
        .encrypt_for_group(&group.to_string(), &[], &text_of("segunda"))
        .unwrap();
    let skmsg = Node {
        tag: "message".into(),
        attrs: vec![
            ("from".into(), AttrValue::Jid(group.clone())),
            ("participant".into(), AttrValue::Jid(alice_jid.clone())),
            ("id".into(), text("G2")),
        ],
        content: Content::Nodes(vec![Node {
            tag: "enc".into(),
            attrs: vec![("v".into(), text("2")), ("type".into(), text("skmsg"))],
            content: Content::Bytes(next.sender_key_message),
        }]),
    };
    let events = bob.handle_message(&skmsg).unwrap();
    assert!(
        matches!(&events[..], [Event::Message { content, .. }] if *content == text_of("segunda")),
        "{events:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reenvio_para_o_proprio_aparelho_vai_embrulhado() {
    let dir = dir("reenvio-proprio");
    let mut alice = open(&dir.join("a.bin"), 1);
    let carol_jid = jid("5511900000003");
    let alice_phone = Jid::Device {
        user: "5511900000001".into(),
        domain_type: 0,
        device: 0,
    };
    let content = MessageContent::Text {
        text: "para Carol".into(),
        context: TextContext::default(),
    };
    alice.remember_sent(&carol_jid, "P1", content.clone());
    let original = Node {
        tag: "message".into(),
        attrs: vec![
            ("from".into(), AttrValue::Jid(alice_phone.clone())),
            ("id".into(), text("P1")),
            ("t".into(), text("1700000000")),
        ],
        content: Content::None,
    };

    let mut phone = open(&dir.join("p.bin"), 8);
    let receipt = retry_from(
        &original,
        &mut phone,
        &[
            ("from", AttrValue::Jid(alice_phone.clone())),
            ("recipient", AttrValue::Jid(carol_jid.clone())),
        ],
    );
    let resend = alice.resend_for_retry(&receipt).unwrap().expect("reenvio");
    assert_eq!(
        resend.attr("recipient"),
        Some(&AttrValue::Jid(carol_jid.clone()))
    );
    assert_eq!(resend.attr("device_fanout"), Some(&text("false")));
    let received = as_received(resend, &[("from", AttrValue::Jid(jid("5511900000001")))]);
    let events = phone.handle_message(&received).unwrap();
    assert!(
        matches!(&events[..], [Event::Message { content: c, sent_to: Some(to), .. }] if *c == content && *to == carol_jid.to_string()),
        "{events:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(start_paused = true)]
async fn atualizacao_ao_vivo_de_canal_vira_evento() {
    let dir = dir("canal-ao-vivo");
    let mut bob = open(&dir.join("b.bin"), 2);
    let channel = Jid::Pair {
        user: Some("120363000000000099".into()),
        server: "newsletter".into(),
    };
    let mut stream = Scripted::default();
    stream.incoming.push_back(Node {
        tag: "notification".into(),
        attrs: vec![
            ("from".into(), AttrValue::Jid(channel.clone())),
            ("id".into(), text("nl1")),
            ("type".into(), text("newsletter")),
            ("t".into(), text("1700000000")),
        ],
        content: Content::Nodes(vec![Node {
            tag: "live_updates".into(),
            attrs: vec![],
            content: Content::Nodes(vec![Node {
                tag: "messages".into(),
                attrs: vec![],
                content: Content::Nodes(vec![Node {
                    tag: "message".into(),
                    attrs: vec![("server_id".into(), text("10")), ("id".into(), text("N1"))],
                    content: Content::Nodes(vec![node_with(
                        "views_count",
                        &[("count", text("8"))],
                    )]),
                }]),
            }]),
        }]),
    });
    let (end, events) = run(&mut stream, &mut bob, Duration::from_secs(1)).await;
    assert_eq!(end.unwrap(), SessionEnd::Shutdown);
    assert!(
        matches!(&events[..], [ClientEvent::NewsletterLiveUpdate(u)] if u.newsletter == channel && u.messages[0].views == 8),
        "{events:?}"
    );
    assert_eq!(stream.sent[0].tag, "ack");
    let _ = std::fs::remove_dir_all(&dir);
}

fn peer_messages(sent: &[Node]) -> Vec<Node> {
    sent.iter()
        .filter(|n| n.tag == "message" && n.attr("category") == Some(&text("peer")))
        .cloned()
        .collect()
}

#[tokio::test(start_paused = true)]
async fn mensagem_indecifravel_e_pedida_ao_aparelho_principal() {
    use ferrux::history::HistoryMessage;
    use ferrux::message::MessageKey;

    let dir = dir("celular");
    let mut alice = open(&dir.join("a.bin"), 1);
    let mut web = open(&dir.join("w.bin"), 2);
    let mut phone = open(&dir.join("p.bin"), 3);
    let own_lid = Jid::Pair {
        user: Some("930".into()),
        server: "lid".into(),
    };
    let web_jid = Jid::Device {
        user: "930".into(),
        domain_type: 1,
        device: 7,
    };
    web.set_own_jid(
        &Jid::Device {
            user: "5511900000002".into(),
            domain_type: 0,
            device: 7,
        },
        Some(&own_lid),
    )
    .unwrap();
    phone
        .set_own_jid(&jid("5511900000002"), Some(&own_lid))
        .unwrap();
    let hello = MessageContent::Text {
        text: "oi".into(),
        context: TextContext::default(),
    };

    // Sem sessão com o aparelho principal, nada sai.
    let mut stream = Scripted::default();
    stream
        .incoming
        .push_back(broken_from_alice(&mut alice, &web, "3EB0P0", None));
    run(&mut stream, &mut web, Duration::from_secs(6))
        .await
        .0
        .unwrap();
    assert!(peer_messages(&stream.sent).is_empty());
    web.encrypt_for("930@lid", Some(&phone.state().bundle(None)), &hello)
        .unwrap();

    // Antes de 5 s, nada; a mensagem decifrada a tempo cancela o pedido.
    let mut stream = Scripted::default();
    stream
        .incoming
        .push_back(broken_from_alice(&mut alice, &web, "3EB0P1", None));
    run(&mut stream, &mut web, Duration::from_secs(4))
        .await
        .0
        .unwrap();
    assert!(peer_messages(&stream.sent).is_empty(), "antes do prazo");
    let mut stream = Scripted::default();
    stream
        .incoming
        .push_back(broken_from_alice(&mut alice, &web, "3EB0P2", None));
    stream
        .incoming
        .push_back(message_from_alice(&mut alice, &web, "3EB0P2", "chegou"));
    run(&mut stream, &mut web, Duration::from_secs(6))
        .await
        .0
        .unwrap();
    assert!(peer_messages(&stream.sent).is_empty(), "cancelado");

    // Depois do prazo, o pedido vai ao aparelho principal.
    let mut stream = Scripted::default();
    stream
        .incoming
        .push_back(broken_from_alice(&mut alice, &web, "3EB0P3", None));
    run(&mut stream, &mut web, Duration::from_secs(6))
        .await
        .0
        .unwrap();
    let [request] = &peer_messages(&stream.sent)[..] else {
        panic!("{:?}", stream.sent)
    };
    assert_eq!(
        request.attr("to"),
        Some(&AttrValue::Jid(jid("5511900000002")))
    );
    assert_eq!(request.attr("type"), Some(&text("text")));
    assert_eq!(children(request)[0].tag, "meta");
    assert_eq!(children(request)[1].attr("type"), Some(&text("pkmsg")));

    // O aparelho principal decifra o pedido.
    let mut delivered = request.clone();
    delivered.attrs.retain(|(k, _)| k != "to");
    delivered
        .attrs
        .push(("from".into(), AttrValue::Jid(web_jid.clone())));
    let events = phone.handle_message(&delivered).unwrap();
    let key = MessageKey {
        remote_jid: "5511900000001@s.whatsapp.net".into(),
        from_me: false,
        id: "3EB0P3".into(),
        participant: None,
    };
    assert!(
        matches!(&events[..], [Event::Message { content: MessageContent::RequestUnavailable { keys }, .. }] if keys == std::slice::from_ref(&key)),
        "{events:?}"
    );

    // E responde com a mensagem decifrada.
    let request_id = match request.attr("id") {
        Some(AttrValue::Text(id)) => id.clone(),
        _ => panic!(),
    };
    let response = MessageContent::UnavailableResponse {
        request_id: request_id.clone(),
        messages: vec![HistoryMessage {
            key: key.clone(),
            timestamp: 1_700_000_000,
            content: hello.clone(),
        }],
    };
    let (_, enc) = phone
        .encrypt_for(&web_jid.to_string(), None, &response)
        .unwrap();
    let from_phone = Node {
        tag: "message".into(),
        attrs: vec![
            ("from".into(), AttrValue::Jid(own_lid.clone())),
            ("id".into(), text("3EB0R9")),
            ("type".into(), text("text")),
            ("category".into(), text("peer")),
        ],
        content: Content::Nodes(vec![enc]),
    };
    let events = web.handle_message(&from_phone).unwrap();
    assert!(
        matches!(&events[..], [Event::Message { content: MessageContent::UnavailableResponse { request_id: r, messages }, .. }]
            if *r == request_id && messages[0].key == key && messages[0].content == hello),
        "{events:?}"
    );

    // A mesma resposta vinda de outra pessoa é recusada.
    let (_, enc) = alice
        .encrypt_for(&jid("5511900000002").to_string(), None, &response)
        .unwrap();
    let forged = Node {
        tag: "message".into(),
        attrs: vec![
            ("from".into(), AttrValue::Jid(jid("5511900000001"))),
            ("id".into(), text("3EB0F1")),
            ("type".into(), text("text")),
        ],
        content: Content::Nodes(vec![enc]),
    };
    let events = web.handle_message(&forged).unwrap();
    assert!(
        matches!(
            &events[..],
            [Event::Message {
                content: MessageContent::Unsupported,
                ..
            }]
        ),
        "{events:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(start_paused = true)]
async fn pedidos_enviados_pela_sessao_recebem_resposta_ou_prazo() {
    use ferrux::client::{REQUEST_TIMEOUT, RequestError, request, run_session_with_requests};
    use ferrux::message::message_stanza;

    let dir = dir("pedidos");
    let mut alice = open(&dir.join("a.bin"), 1);
    let mut bob = open(&dir.join("b.bin"), 2);
    let bundle = bob.state().bundle(None);
    let mut stream = Scripted {
        answer_requests: true,
        ..Scripted::default()
    };
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();

    let client = async move {
        // Mensagem cifrada dentro da sessão e lembrada para reenvio.
        let (req, message_ack) = request(move |device| {
            let content = MessageContent::Text {
                text: "oi".into(),
                context: TextContext::default(),
            };
            let to = jid("5511900000002");
            let (_, enc) = device.encrypt_for(&to.to_string(), Some(&bundle), &content)?;
            device.remember_sent(&to, "3EB0S1", content.clone());
            Ok(message_stanza(
                "3EB0S1",
                to.clone(),
                content.stanza_type(),
                None,
                vec![(to, enc)],
                None,
            ))
        });
        tx.send(req).await.unwrap();
        let ack = message_ack.await.unwrap().unwrap();
        assert_eq!(
            (ack.tag.as_str(), ack.attr("id")),
            ("ack", Some(&text("3EB0S1")))
        );

        // Falha ao montar: o erro volta, a sessão segue.
        let (req, failed) = request(|device| {
            let content = MessageContent::Text {
                text: "x".into(),
                context: TextContext::default(),
            };
            let (_, enc) = device.encrypt_for("5511999999999@s.whatsapp.net", None, &content)?;
            Ok(enc)
        });
        tx.send(req).await.unwrap();
        assert!(matches!(
            failed.await.unwrap(),
            Err(RequestError::Device(_))
        ));
        let (req, no_id) = request(|_| Ok(node_with("iq", &[("type", text("get"))])));
        tx.send(req).await.unwrap();
        assert!(matches!(no_id.await.unwrap(), Err(RequestError::NoId)));

        // IQ respondido e IQ sem resposta até o prazo.
        let (req, answered) = request(|_| {
            Ok(node_with(
                "iq",
                &[("id", text("q1")), ("type", text("get"))],
            ))
        });
        tx.send(req).await.unwrap();
        let (req, silent) = request(|_| {
            Ok(node_with(
                "iq",
                &[("id", text("mudo-1")), ("type", text("get"))],
            ))
        });
        tx.send(req).await.unwrap();
        assert_eq!(
            answered.await.unwrap().unwrap().attr("type"),
            Some(&text("result"))
        );
        let started = tokio::time::Instant::now();
        assert!(matches!(silent.await.unwrap(), Err(RequestError::Timeout)));
        assert!(started.elapsed() <= REQUEST_TIMEOUT);
        stop.send(()).unwrap();
    };
    let mut events = Vec::new();
    let end = {
        let mut on_event = |e| events.push(e);
        let session = run_session_with_requests(
            &mut stream,
            &mut alice,
            Duration::from_secs(3600),
            &mut on_event,
            async {
                let _ = stopped.await;
            },
            &mut rx,
        );
        tokio::join!(session, client).0
    };
    assert_eq!(end.unwrap(), SessionEnd::Shutdown);
    assert!(events.is_empty(), "respostas não viram eventos: {events:?}");

    // O envio ficou lembrado: o pedido de reenvio de Bob é atendido.
    let sent = stream
        .sent
        .iter()
        .find(|n| n.tag == "message")
        .unwrap()
        .clone();
    let received = as_received(
        sent,
        &[
            ("from", AttrValue::Jid(jid("5511900000001"))),
            ("t", text("1700000000")),
        ],
    );
    let receipt = retry_from(
        &received,
        &mut bob,
        &[("from", AttrValue::Jid(jid("5511900000002")))],
    );
    assert!(alice.resend_for_retry(&receipt).unwrap().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}
