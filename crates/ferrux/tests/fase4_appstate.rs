//! App State Sync comparado com o whatsmeow (`fixtures/whatsmeow_appstate.tsv`):
//! snapshot, patch com remoção, LTHash, MACs e patch de saída byte a byte.

use std::collections::HashMap;

use ferrux::appstate::{
    AppAction, AppStateError, AppStateKeys, HashState, Operation, PendingMutation, decode_patch,
    decode_snapshot, encode_patch,
};

const NAME: &str = "regular_high";
const JID: &str = "5511900000002@s.whatsapp.net";

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn field(name: &str) -> Vec<u8> {
    let line = include_str!("fixtures/whatsmeow_appstate.tsv")
        .lines()
        .find(|l| l.starts_with(&format!("{name}\t")))
        .unwrap();
    hex(line.split('\t').nth(1).unwrap())
}

fn keys(id: &[u8]) -> Option<AppStateKeys> {
    (id == field("key_id")).then(|| AppStateKeys::expand(&field("key_data")))
}

#[test]
fn snapshot_e_patch_do_whatsmeow() {
    let (mutations, state) = decode_snapshot(NAME, &field("snapshot"), &keys).unwrap();
    assert_eq!(state.version, 1);
    assert_eq!(state.hash.as_slice(), field("hash_snapshot"));
    assert_eq!(mutations.len(), 2);
    assert_eq!(mutations[0].index, ["mute", JID]);
    assert_eq!(
        mutations[0].action,
        AppAction::Mute {
            muted: true,
            until: Some(1_800_003_600_000)
        }
    );
    assert_eq!(mutations[0].timestamp, Some(1_800_000_000_000));
    assert_eq!(mutations[1].action, AppAction::Pin(true));

    let stored: HashMap<[u8; 32], [u8; 32]> = mutations
        .iter()
        .map(|m| (m.index_mac, m.value_mac))
        .collect();
    let previous = |index: &[u8; 32]| stored.get(index).copied();
    let (changes, next) = decode_patch(NAME, &field("patch"), &state, &keys, &previous).unwrap();
    assert_eq!(next.version, 2);
    assert_eq!(next.hash.as_slice(), field("hash_patch"));
    assert_eq!(changes[0].operation, Operation::Remove);
    assert_eq!(changes[0].index, ["pin_v1", JID]);
    assert_eq!(changes[1].action, AppAction::MarkRead(true));

    // Patch de saída igual byte a byte, com os mesmos IVs do gerador.
    let pending = [
        PendingMutation {
            operation: Operation::Remove,
            index: vec!["pin_v1".into(), JID.into()],
            action: AppAction::Pin(false),
            version: 2,
            timestamp_ms: 1_800_000_000_000,
        },
        PendingMutation {
            operation: Operation::Set,
            index: vec!["markChatAsRead".into(), JID.into()],
            action: AppAction::MarkRead(true),
            version: 2,
            timestamp_ms: 1_800_000_000_000,
        },
    ];
    let mut ivs = [[3u8; 16], [4u8; 16]].into_iter();
    let (bytes, encoded_state) = encode_patch(
        NAME,
        &keys(&field("key_id")).unwrap(),
        &field("key_id"),
        &state,
        &pending,
        &mut || ivs.next().unwrap(),
        &previous,
    )
    .unwrap();
    assert_eq!(bytes, field("patch_outgoing"));
    assert_eq!(encoded_state, next);
}

#[test]
fn recusa_patch_adulterado_antigo_ou_sem_chave() {
    let (mutations, state) = decode_snapshot(NAME, &field("snapshot"), &keys).unwrap();
    let stored: HashMap<[u8; 32], [u8; 32]> = mutations
        .iter()
        .map(|m| (m.index_mac, m.value_mac))
        .collect();
    let previous = |index: &[u8; 32]| stored.get(index).copied();
    let patch = field("patch");

    // Sem o MAC de valor anterior, o LTHash diverge.
    assert_eq!(
        decode_patch(NAME, &patch, &state, &keys, &|_| None),
        Err(AppStateError::LtHashMismatch)
    );
    // Nome de coleção errado muda os MACs.
    assert_eq!(
        decode_patch("regular", &patch, &state, &keys, &previous),
        Err(AppStateError::LtHashMismatch)
    );
    // Versão já aplicada.
    let applied = HashState {
        version: 2,
        ..state.clone()
    };
    assert_eq!(
        decode_patch(NAME, &patch, &applied, &keys, &previous),
        Err(AppStateError::StaleVersion)
    );
    // Chave desconhecida.
    assert!(matches!(
        decode_patch(NAME, &patch, &state, &|_| None, &previous),
        Err(AppStateError::MissingKey(_))
    ));
    // Qualquer byte alterado é recusado sem pânico.
    for i in 0..patch.len() {
        let mut bad = patch.clone();
        bad[i] ^= 0x01;
        assert!(
            decode_patch(NAME, &bad, &state, &keys, &previous).is_err(),
            "byte {i}"
        );
    }
    let mut snapshot = field("snapshot");
    let n = snapshot.len();
    snapshot[n - 40] ^= 1;
    assert!(decode_snapshot(NAME, &snapshot, &keys).is_err());
}
