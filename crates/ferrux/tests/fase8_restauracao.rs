//! Fase 8 (modo local): backup com outra chave, perda do arquivo principal e
//! restauração. O dispositivo restaurado continua a sessão de onde o backup
//! parou, e um backup adulterado não é restaurado.

use ferrux::device::{Device, DeviceState, Event};
use ferrux::message::{MessageContent, TextContext};
use ferrux::store::{EncryptedStore, StoreError};
use ferrux::{AttrValue, Content, Jid, KeyPair, Node};

fn new_state(seed: u8) -> DeviceState {
    DeviceState::new(
        u32::from(seed),
        KeyPair::generate(),
        KeyPair::generate(),
        &[seed; 64],
    )
}

fn text(body: &str) -> MessageContent {
    MessageContent::Text {
        text: body.into(),
        context: TextContext::default(),
    }
}

fn incoming(alice: &mut Device, bob: &Device, id: &str, body: &str) -> Node {
    let (_, enc) = alice
        .encrypt_for("bob", Some(&bob.state().bundle(None)), &text(body))
        .unwrap();
    let from = Jid::Pair {
        user: Some("5511900000001".into()),
        server: "s.whatsapp.net".into(),
    };
    Node {
        tag: "message".into(),
        attrs: vec![
            ("from".into(), AttrValue::Jid(from)),
            ("id".into(), AttrValue::Text(id.into())),
            ("type".into(), AttrValue::Text("text".into())),
        ],
        content: Content::Nodes(vec![enc]),
    }
}

fn delivered(events: Vec<Event>) -> Vec<String> {
    events
        .into_iter()
        .filter_map(|e| match e {
            Event::Message {
                content: MessageContent::Text { text, .. },
                ..
            } => Some(text),
            _ => None,
        })
        .collect()
}

#[test]
fn backup_restaura_a_sessao_com_outra_chave() {
    let dir = std::env::temp_dir().join(format!("ferrux-fase8-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let main_path = dir.join("bob.bin");
    let main = || EncryptedStore::new(&main_path, &[2; 32]);
    let backup = EncryptedStore::new(dir.join("backup.bin"), &[9; 32]);

    let mut alice = Device::open(EncryptedStore::new(dir.join("alice.bin"), &[1; 32]), || {
        new_state(1)
    })
    .unwrap();
    let mut bob = Device::open(main(), || new_state(2)).unwrap();
    let first = incoming(&mut alice, &bob, "1", "antes do backup");
    assert_eq!(
        delivered(bob.handle_message(&first).unwrap()),
        ["antes do backup"]
    );

    assert!(main().copy_to(&backup).unwrap());
    assert!(matches!(
        EncryptedStore::new(dir.join("backup.bin"), &[2; 32]).load(),
        Err(StoreError::Authentication)
    ));

    let second = incoming(&mut alice, &bob, "2", "depois do backup");
    drop(bob);
    std::fs::remove_file(&main_path).unwrap();

    assert!(backup.copy_to(&main()).unwrap());
    let mut restored = Device::open(main(), || panic!("o estado restaurado deve existir")).unwrap();
    assert!(
        restored.handle_message(&first).unwrap().is_empty(),
        "deduplicação restaurada"
    );
    assert_eq!(
        delivered(restored.handle_message(&second).unwrap()),
        ["depois do backup"]
    );

    let mut bytes = std::fs::read(backup.path()).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    std::fs::write(backup.path(), &bytes).unwrap();
    let before = std::fs::read(&main_path).unwrap();
    assert!(matches!(
        backup.copy_to(&main()),
        Err(StoreError::Authentication)
    ));
    assert_eq!(
        std::fs::read(&main_path).unwrap(),
        before,
        "restauração recusada não toca o destino"
    );
    assert!(
        !EncryptedStore::new(dir.join("nada.bin"), &[0; 32])
            .copy_to(&backup)
            .unwrap()
    );
    let _ = std::fs::remove_dir_all(&dir);
}
