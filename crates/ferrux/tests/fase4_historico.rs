//! History Sync com dados gerados pelo whatsmeow
//! (`fixtures/whatsmeow_history.tsv`): notificação → chave → decifra →
//! zlib → `HistorySync`.

use ferrux::history::{HistoryError, decode_history};
use ferrux::media::{MediaKind, decrypt_media};
use ferrux::message::{MessageContent, MessageKey, TextContext};

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn field(name: &str) -> Vec<u8> {
    let line = include_str!("fixtures/whatsmeow_history.tsv")
        .lines()
        .find(|l| l.starts_with(name))
        .unwrap();
    hex(line.split('\t').nth(1).unwrap())
}

#[test]
fn historico_do_whatsmeow_de_ponta_a_ponta_local() {
    let Some(MessageContent::HistorySync(n)) = MessageContent::decode(&field("notification"))
    else {
        panic!("notificação não reconhecida")
    };
    assert_eq!((n.sync_type, n.chunk_order, n.progress), (0, 1, 42));
    assert_eq!(n.direct_path, "/v/t62.ferrux/sintetico");
    assert!(!format!("{n:?}").contains("media_key"));

    let compressed = decrypt_media(
        &field("blob"),
        &n.media_key,
        MediaKind::History,
        &n.file_enc_sha256,
        &n.file_sha256,
        1 << 20,
    )
    .unwrap();
    assert_eq!(compressed.len() as u64, n.file_length);
    let history = decode_history(&compressed, 1 << 20).unwrap();

    assert_eq!(
        (history.sync_type, history.chunk_order, history.progress),
        (0, 1, 42)
    );
    assert_eq!(
        history.pushnames,
        [(
            "5511900000002@s.whatsapp.net".to_owned(),
            "Fulano".to_owned()
        )]
    );
    assert_eq!(history.conversations.len(), 2);
    assert!(history.conversations[1].messages.is_empty());
    let chat = &history.conversations[0];
    assert_eq!(chat.id, "5511900000002@s.whatsapp.net");
    let key = |id: &str, from_me| MessageKey {
        remote_jid: "5511900000002@s.whatsapp.net".into(),
        from_me,
        id: id.into(),
        participant: None,
    };
    assert_eq!(chat.messages[0].key, key("3EB0H1", false));
    assert_eq!(chat.messages[0].timestamp, 1_800_000_000);
    assert_eq!(
        chat.messages[0].content,
        MessageContent::Text {
            text: "oi do histórico".into(),
            context: TextContext::default()
        }
    );
    assert_eq!(
        chat.messages[1].content,
        MessageContent::Reaction {
            key: key("3EB0H1", false),
            emoji: "👍".into(),
            timestamp_ms: 1_800_000_060_000
        }
    );

    // Limite de descompressão e dados inválidos.
    assert_eq!(
        decode_history(&compressed, 16),
        Err(HistoryError::Decompression)
    );
    assert_eq!(
        decode_history(b"nao e zlib", 1 << 20),
        Err(HistoryError::Decompression)
    );
}
