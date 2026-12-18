//! Conteúdo de mensagens comparado byte a byte com o Protobuf gerado pelo
//! whatsmeow (`tests/fixtures/whatsmeow_content.tsv`).

use ferrux::message::{Coordinates, MessageContent, MessageKey, TextContext};

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn vector(name: &str) -> (Vec<u8>, Option<String>) {
    let line = include_str!("fixtures/whatsmeow_content.tsv")
        .lines()
        .find(|l| l.starts_with(&format!("{name}\t")))
        .unwrap();
    let f: Vec<&str> = line.split('\t').collect();
    (hex(f[1]), Some(f[2].to_owned()).filter(|s| !s.is_empty()))
}

fn key(from_me: bool) -> MessageKey {
    MessageKey {
        remote_jid: "5511900000002@s.whatsapp.net".into(),
        from_me,
        id: "3EB0ALVO".into(),
        participant: None,
    }
}

fn expected() -> Vec<(&'static str, MessageContent)> {
    vec![
        (
            "edit",
            MessageContent::Edit {
                key: key(true),
                text: "texto novo".into(),
                timestamp_ms: 1_800_000_000_000,
            },
        ),
        ("revoke", MessageContent::Revoke { key: key(true) }),
        ("admin_revoke", MessageContent::Revoke { key: key(false) }),
        (
            "forwarded",
            MessageContent::Text {
                text: "encaminhada".into(),
                context: TextContext {
                    forwarding_score: 3,
                    expiration: 86_400,
                    ..Default::default()
                },
            },
        ),
        (
            "contact",
            MessageContent::Contact {
                display_name: "Fulano".into(),
                vcard: "BEGIN:VCARD\nVERSION:3.0\nFN:Fulano\nEND:VCARD".into(),
            },
        ),
        (
            "location",
            MessageContent::Location {
                at: Coordinates {
                    latitude: -23.5505,
                    longitude: -46.6333,
                },
                name: Some("Praça".into()),
                address: Some("Centro".into()),
            },
        ),
        (
            "live_location",
            MessageContent::LiveLocation {
                at: Coordinates {
                    latitude: -22.9068,
                    longitude: -43.1729,
                },
                caption: Some("a caminho".into()),
                sequence: 7,
            },
        ),
    ]
}

#[test]
fn codifica_igual_ao_whatsmeow() {
    assert_eq!(
        include_str!("fixtures/whatsmeow_content.tsv")
            .lines()
            .count(),
        8
    );
    for (name, content) in expected() {
        let (bytes, edit) = vector(name);
        assert_eq!(content.encode(), bytes, "{name}");
        assert_eq!(
            MessageContent::decode(&bytes),
            Some(content.clone()),
            "{name}"
        );
        assert_eq!(content.edit_attribute().map(str::to_owned), edit, "{name}");
        assert_eq!(content.stanza_type(), "text");
    }
}

#[test]
fn desembrulha_mensagem_temporaria() {
    let (bytes, _) = vector("ephemeral");
    assert_eq!(
        MessageContent::decode(&bytes),
        Some(MessageContent::Text {
            text: "some".into(),
            context: TextContext::default()
        })
    );
}

#[test]
fn coordenadas_invalidas_nao_viram_localizacao() {
    let invalid = MessageContent::Location {
        at: Coordinates {
            latitude: 91.0,
            longitude: 0.0,
        },
        name: None,
        address: None,
    };
    assert_eq!(
        MessageContent::decode(&invalid.encode()),
        Some(MessageContent::Unsupported)
    );
    let nan = MessageContent::LiveLocation {
        at: Coordinates {
            latitude: f64::NAN,
            longitude: 0.0,
        },
        caption: None,
        sequence: 0,
    };
    assert_eq!(
        MessageContent::decode(&nan.encode()),
        Some(MessageContent::Unsupported)
    );
}

#[test]
fn edicao_sem_texto_nao_e_aceita() {
    // protocolMessage { type = MESSAGE_EDIT (14) } sem editedMessage.
    assert_eq!(
        MessageContent::decode(&[0x62, 2, 0x10, 14]),
        Some(MessageContent::Unsupported)
    );
    // protocolMessage { type = REVOKE } sem chave.
    assert_eq!(
        MessageContent::decode(&[0x62, 2, 0x10, 0]),
        Some(MessageContent::Unsupported)
    );
}
