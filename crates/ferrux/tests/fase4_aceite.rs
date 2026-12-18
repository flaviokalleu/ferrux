//! Aceite local da fase 4 entre dois `Device` Ferrux com estado gravado:
//! entrega fora de ordem, duplicação, falha no meio da persistência e
//! reinício. Confere o estado final e os eventos vistos pelo consumidor.

use std::path::{Path, PathBuf};

use ferrux::device::{Device, DeviceError, DeviceState, Event};
use ferrux::message::{MessageContent, TextContext};
use ferrux::store::EncryptedStore;
use ferrux::{AttrValue, Content, Jid, KeyPair, Node, decode_node, encode_node};

const ALICE: &str = "5511900000001";
const BOB: &str = "5511900000002";

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ferrux-aceite-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn address(user: &str) -> String {
    jid(user).to_string()
}

fn jid(user: &str) -> Jid {
    Jid::Pair {
        user: Some(user.into()),
        server: "s.whatsapp.net".into(),
    }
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

fn text(body: &str) -> MessageContent {
    MessageContent::Text {
        text: body.into(),
        context: TextContext::default(),
    }
}

/// Stanza `message` como chegaria do servidor, passando pelo codificador binário.
fn stanza(from: &str, id: &str, enc: Node) -> Node {
    let node = Node {
        tag: "message".into(),
        attrs: vec![
            ("from".into(), AttrValue::Jid(jid(from))),
            ("id".into(), AttrValue::Text(id.into())),
            ("type".into(), AttrValue::Text("text".into())),
            ("t".into(), AttrValue::Text("1800000000".into())),
        ],
        content: Content::Nodes(vec![enc]),
    };
    decode_node(&encode_node(&node).unwrap()).unwrap()
}

fn texts(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .map(|e| match e {
            Event::Message {
                content: MessageContent::Text { text, .. },
                ..
            } => text.clone(),
            other => panic!("evento inesperado: {other:?}"),
        })
        .collect()
}

#[test]
fn fora_de_ordem_duplicada_falha_de_gravacao_e_reinicio() {
    let (dir_a, dir_b) = (dir("alice"), dir("bob"));
    let mut alice = open(&dir_a.join("estado.bin"), 1);
    let bob_path = dir_b.join("estado.bin");
    let mut bob = open(&bob_path, 2);
    let published = bob.add_pre_keys(3).unwrap();
    let bundle = bob.state().bundle(Some(published[0].0));

    let mut sent = Vec::new();
    for (i, body) in ["um", "dois", "três", "quatro", "cinco"].iter().enumerate() {
        let (_, enc) = alice
            .encrypt_for(&address(BOB), Some(&bundle), &text(body))
            .unwrap();
        sent.push(stanza(ALICE, &format!("3EB0{i}"), enc));
    }

    // Fora de ordem: 3, 1, 2. Cada uma sai uma única vez.
    let mut seen = Vec::new();
    for i in [2, 0, 1] {
        seen.extend(texts(&bob.handle_message(&sent[i]).unwrap()));
    }
    assert_eq!(seen, ["três", "um", "dois"]);
    assert_eq!(bob.state().pre_key_count(), 2, "a prekey usada foi apagada");
    assert_eq!(
        bob.state().identity(&address(ALICE)),
        Some(alice.state().local().identity.public())
    );

    // Duplicadas não geram evento.
    assert!(bob.handle_message(&sent[0]).unwrap().is_empty());
    assert!(bob.handle_message(&sent[2]).unwrap().is_empty());

    // Falha no meio da persistência: nada muda e nenhum evento sai.
    let before = bob.state().to_bytes();
    std::fs::remove_dir_all(&dir_b).unwrap();
    assert!(matches!(
        bob.handle_message(&sent[3]),
        Err(DeviceError::Store(_))
    ));
    assert_eq!(bob.state().to_bytes(), before);
    // A reentrega após o conserto funciona uma única vez.
    std::fs::create_dir_all(&dir_b).unwrap();
    assert_eq!(texts(&bob.handle_message(&sent[3]).unwrap()), ["quatro"]);
    assert!(bob.handle_message(&sent[3]).unwrap().is_empty());

    // Reinício: o estado volta do disco, reentregas continuam descartadas e
    // a sessão continua válida.
    drop(bob);
    let mut bob = open(&bob_path, 2);
    for (i, node) in sent[..4].iter().enumerate() {
        assert!(
            bob.handle_message(node).unwrap().is_empty(),
            "reentrega {i} após reinício"
        );
    }
    assert_eq!(texts(&bob.handle_message(&sent[4]).unwrap()), ["cinco"]);
    assert_eq!(bob.state().pre_key_count(), 2);

    // Resposta de Bob para Alice já usa a sessão (msg, não pkmsg).
    let (kind, enc) = bob
        .encrypt_for(&address(ALICE), None, &text("recebi"))
        .unwrap();
    assert_eq!(kind, ferrux::message::EncKind::Whisper);
    assert_eq!(
        texts(&alice.handle_message(&stanza(BOB, "3EB0R", enc)).unwrap()),
        ["recebi"]
    );

    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_b);
}

#[test]
fn mensagem_nao_decifrada_nao_altera_estado_e_pode_ser_reentregue() {
    let dir = dir("falha");
    let mut alice = open(&dir.join("a.bin"), 3);
    let mut bob = open(&dir.join("b.bin"), 4);
    let bundle = bob.state().bundle(None);
    let (_, mut enc) = alice
        .encrypt_for(&address(BOB), Some(&bundle), &text("oi"))
        .unwrap();
    let good = stanza(ALICE, "3EB0X", enc.clone());

    // Cifra adulterada: evento de falha, estado igual, ID não marcado como visto.
    if let Content::Bytes(bytes) = &mut enc.content {
        let n = bytes.len();
        bytes[n - 9] ^= 1;
    }
    let before = bob.state().to_bytes();
    let events = bob.handle_message(&stanza(ALICE, "3EB0X", enc)).unwrap();
    assert!(matches!(events.as_slice(), [Event::Undecryptable { .. }]));
    assert_eq!(bob.state().to_bytes(), before);
    assert_eq!(texts(&bob.handle_message(&good).unwrap()), ["oi"]);

    // Sem sessão e sem pacote: erro tipado.
    assert!(matches!(
        bob.encrypt_for("ninguem@s.whatsapp.net", None, &text("x")),
        Err(DeviceError::NoSession)
    ));
    assert!(!format!("{bob:?}").contains("oi"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn estado_gravado_ida_e_volta_e_dados_invalidos() {
    let state = DeviceState::new(7, KeyPair::generate(), KeyPair::generate(), &[1; 64]);
    let bytes = state.to_bytes();
    let back = DeviceState::from_bytes(&bytes).unwrap();
    assert_eq!(back.to_bytes(), bytes);
    assert!(DeviceState::from_bytes(&bytes[..bytes.len() - 1]).is_err());
    assert!(DeviceState::from_bytes(&[0xFF; 8]).is_err());
}
