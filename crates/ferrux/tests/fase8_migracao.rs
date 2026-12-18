//! Aceite da fase 8: migração de sessão entre workers com leases e fencing.
//! O worker antigo cai no meio da migração; o novo assume depois do prazo e o
//! antigo, mesmo voltando, não consegue mais gravar.

use std::path::Path;
use std::time::Duration;

use ferrux::device::{Device, DeviceState, Event};
use ferrux::lease::{FencedStore, LeaseError, LeaseTable};
use ferrux::message::{MessageContent, TextContext};
use ferrux::store::{EncryptedStore, StoreError};
use ferrux::{AttrValue, Content, Jid, KeyPair, Node};

const SESSION: &str = "cliente-a/5511900000002";
const TTL: Duration = Duration::from_millis(80);

fn new_state(seed: u8) -> DeviceState {
    DeviceState::new(
        u32::from(seed),
        KeyPair::generate(),
        KeyPair::generate(),
        &[seed; 64],
    )
}

fn message(alice: &mut Device, bob: &DeviceState, id: &str, body: &str) -> Node {
    let content = MessageContent::Text {
        text: body.into(),
        context: TextContext::default(),
    };
    let (_, enc) = alice
        .encrypt_for("bob", Some(&bob.bundle(None)), &content)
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

fn texts(events: Vec<Event>) -> Vec<String> {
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

fn worker(
    table: &LeaseTable,
    path: &Path,
    name: &str,
) -> Result<Device<FencedStore<EncryptedStore>>, LeaseError> {
    let token = table.acquire(SESSION, name, TTL)?;
    let store = FencedStore::new(
        EncryptedStore::new(path, &[2; 32]),
        table.clone(),
        SESSION,
        token,
    );
    Ok(Device::open(store, || new_state(2)).unwrap())
}

#[test]
fn worker_antigo_perde_a_escrita_apos_a_transferencia() {
    let dir = std::env::temp_dir().join(format!("ferrux-migracao-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bob.bin");
    let table = LeaseTable::default();
    let mut alice = Device::open(EncryptedStore::new(dir.join("alice.bin"), &[1; 32]), || {
        new_state(1)
    })
    .unwrap();

    let mut a = worker(&table, &path, "worker-a").unwrap();
    let bob_state = a.state().clone();
    let m1 = message(&mut alice, &bob_state, "1", "um");
    let m2 = message(&mut alice, &bob_state, "2", "dois");
    let m3 = message(&mut alice, &bob_state, "3", "três");
    assert_eq!(texts(a.handle_message(&m1).unwrap()), ["um"]);

    // Migração começa; A cai antes de liberar. B não pode assumir ainda.
    assert!(
        matches!(worker(&table, &path, "worker-b"), Err(LeaseError::Held { owner, .. }) if owner == "worker-a")
    );
    std::thread::sleep(TTL + Duration::from_millis(20));
    let mut b = worker(&table, &path, "worker-b").unwrap();
    assert_eq!(texts(b.handle_message(&m2).unwrap()), ["dois"]);

    // A volta com o estado antigo em memória e tenta gravar: recusado, arquivo intacto.
    let before = std::fs::read(&path).unwrap();
    assert!(matches!(
        a.handle_message(&m3),
        Err(ferrux::device::DeviceError::Store(StoreError::Fenced))
    ));
    assert!(matches!(
        table.acquire(SESSION, "worker-a", TTL),
        Err(LeaseError::Held { .. })
    ));
    assert_eq!(std::fs::read(&path).unwrap(), before);

    // B segue: m1 é duplicata, m3 é entregue uma vez.
    assert!(b.handle_message(&m1).unwrap().is_empty());
    assert_eq!(texts(b.handle_message(&m3).unwrap()), ["três"]);

    // Migração ordenada de volta para A: libera, A assume com token maior e vê o estado de B.
    let b_token = table.acquire(SESSION, "worker-b", TTL).unwrap();
    assert!(table.release(SESSION, b_token));
    let mut a2 = worker(&table, &path, "worker-a").unwrap();
    assert!(
        a2.handle_message(&m3).unwrap().is_empty(),
        "A vê o que B gravou"
    );
    assert!(
        matches!(b.handle_message(&m2), Ok(events) if events.is_empty()),
        "duplicata não grava"
    );
    let m4 = message(&mut alice, &bob_state, "4", "quatro");
    assert!(matches!(
        b.handle_message(&m4),
        Err(ferrux::device::DeviceError::Store(StoreError::Fenced))
    ));
    assert_eq!(texts(a2.handle_message(&m4).unwrap()), ["quatro"]);
    assert!(
        !table.release(SESSION, b_token),
        "token antigo não libera o lease novo"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tokens_so_crescem_e_renovacao_mantem_o_token() {
    let table = LeaseTable::default();
    let t1 = table.acquire("s", "a", TTL).unwrap();
    assert_eq!(table.acquire("s", "a", TTL).unwrap(), t1);
    assert!(table.release("s", t1));
    let t2 = table.acquire("s", "b", TTL).unwrap();
    assert!(t2 > t1);
    assert_eq!(
        table.acquire("outra", "a", TTL).unwrap(),
        1,
        "tokens por sessão"
    );
}
