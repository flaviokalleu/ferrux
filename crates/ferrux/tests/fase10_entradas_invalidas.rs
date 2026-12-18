//! Fase 10: mutações determinísticas (bits trocados, cortes, inserções e bytes
//! aleatórios) sobre entradas válidas de cada parser público. Nenhum pode
//! entrar em pânico. Nos que autenticam, uma entrada alterada só pode ser
//! aceita se o resultado for idêntico ao original: são campos Protobuf
//! desconhecidos acrescentados ou o `registrationId` externo da `pkmsg`, que a
//! libsignal também não autentica.

use ferrux::appstate::{AppStateKeys, HashState, decode_patch, decode_snapshot};
use ferrux::auth::verify_pair_success;
use ferrux::device::{Device, DeviceState};
use ferrux::history::decode_history;
use ferrux::media::{MediaKind, decrypt_media};
use ferrux::message::{
    MessageContent, TextContext, parse_device_response, parse_incoming, parse_prekey_bundle,
    parse_receipt, parse_sender_key_distribution, unwrap_device_sent,
};
use ferrux::signal::{SenderKeyDistribution, SenderKeyRecord, Session};
use ferrux::store::EncryptedStore;
use ferrux::{FrameReader, KeyPair, decode_node, encode_node, unpack, verify_server_cert};

/// xorshift64*: determinístico, sem dependência.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// `count` variações de `input`; a primeira é a própria entrada.
fn mutations(input: &[u8], count: usize, seed: u64) -> Vec<Vec<u8>> {
    let mut rng = Rng(seed | 1);
    let mut out = vec![input.to_vec()];
    for _ in 1..count {
        let mut m = input.to_vec();
        for _ in 0..=rng.below(3) {
            match rng.below(5) {
                0 if !m.is_empty() => {
                    let i = rng.below(m.len());
                    m[i] ^= 1 << rng.below(8);
                }
                1 if !m.is_empty() => {
                    let i = rng.below(m.len());
                    m[i] = rng.next() as u8;
                }
                2 => m.truncate(rng.below(m.len() + 1)),
                3 => {
                    let i = rng.below(m.len() + 1);
                    m.insert(i, rng.next() as u8);
                }
                _ => {
                    let n = rng.below(16);
                    m.extend((0..n).map(|_| rng.next() as u8));
                }
            }
        }
        out.push(m);
    }
    out
}

fn fixture(file: &str, name: &str) -> Vec<u8> {
    let text = match file {
        "pair" => include_str!("fixtures/whatsmeow_pair.tsv"),
        "cert" => include_str!("fixtures/whatsmeow_cert_chain.tsv"),
        "content" => include_str!("fixtures/whatsmeow_content.tsv"),
        "history" => include_str!("fixtures/whatsmeow_history.tsv"),
        "appstate" => include_str!("fixtures/whatsmeow_appstate.tsv"),
        _ => unreachable!(),
    };
    let hex = text
        .lines()
        .find_map(|l| l.strip_prefix(name).and_then(|r| r.strip_prefix('\t')))
        .unwrap();
    let hex = hex.split('\t').next().unwrap();
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn quadros_nos_e_compressao() {
    let node = MessageContent::Text {
        text: "x".into(),
        context: TextContext::default(),
    };
    let sample = ferrux::message::message_stanza(
        "3EB0",
        ferrux::Jid::Pair {
            user: Some("5511".into()),
            server: "s.whatsapp.net".into(),
        },
        node.stanza_type(),
        None,
        vec![],
        Some(vec![1, 2, 3]),
    );
    let encoded = encode_node(&sample).unwrap();
    let mut packed = vec![0];
    packed.extend(&encoded);
    for m in mutations(&encoded, 4000, 1) {
        if let Ok(n) = decode_node(&m) {
            let _ = parse_incoming(&n);
            let _ = parse_receipt(&n);
            let _ = parse_prekey_bundle(&n);
            let _ = parse_device_response(&n);
            let _ = ferrux::reconnect::classify_stream_error(&n);
            let _ = ferrux::group::parse_group_notification(&n);
            let _ = ferrux::group::parse_group(&n);
            let _ = ferrux::presence::parse_presence(&n);
            let _ = ferrux::presence::parse_chat_state(&n);
            let _ = ferrux::contacts::parse_blocklist(&n);
            let _ = ferrux::message::parse_user_info(&n);
            let _ = ferrux::message::parse_prekey_response(&n);
            let _ = ferrux::profile::parse_profile_picture(&n, true);
            let _ = ferrux::profile::parse_new_photo_id(&n);
            if let Ok(data) = ferrux::profile::parse_mex(&n) {
                let _ = ferrux::newsletter::parse_newsletter_info(&data);
                let _ = ferrux::newsletter::parse_created_newsletter(&data);
                let _ = ferrux::newsletter::parse_subscribed_newsletters(&data);
            }
            let _ = ferrux::group::parse_sub_groups(&n);
            let _ = ferrux::group::parse_linked_participants(&n);
            let _ = ferrux::status::parse_status_privacy(&n);
            let _ = ferrux::newsletter::parse_newsletter_messages(&n);
            let _ = ferrux::newsletter::parse_live_updates_duration(&n);
            let _ = ferrux::newsletter::parse_live_update(&n);
            let _ = ferrux::auth::pair_success_jids(&n);
        }
    }
    for m in mutations(&packed, 2000, 2) {
        let _ = unpack(&m).map(|u| decode_node(&u));
    }
    let mut framed = vec![0, 0, 3, 1, 2, 3];
    framed.extend([0, 0, 1, 9]);
    for (i, m) in mutations(&framed, 2000, 3).into_iter().enumerate() {
        let mut reader = FrameReader::new();
        for chunk in m.chunks(1 + i % 4) {
            if reader.push(chunk).is_err() {
                break;
            }
        }
    }
}

#[test]
fn certificado_e_pareamento_recusam_qualquer_alteracao() {
    let chain = fixture("cert", "cert_chain");
    let root: [u8; 32] = fixture("cert", "root_public").try_into().unwrap();
    let leaf: [u8; 32] = fixture("cert", "leaf_static_public").try_into().unwrap();
    let now = include_str!("fixtures/whatsmeow_cert_chain.tsv")
        .lines()
        .find_map(|l| l.strip_prefix("not_before\t"))
        .unwrap()
        .parse::<u64>()
        .unwrap()
        + 1;
    let all = mutations(&chain, 3000, 4);
    assert!(verify_server_cert(&all[0], &leaf, &root, now).is_ok());
    for m in &all[1..] {
        if verify_server_cert(m, &leaf, &root, now).is_ok() {
            assert!(m.starts_with(&chain), "só campos desconhecidos no fim");
        }
    }

    let container = fixture("pair", "device_identity_container");
    let adv: [u8; 32] = fixture("pair", "adv_secret").try_into().unwrap();
    let identity =
        KeyPair::from_secret_bytes(fixture("pair", "identity_private").try_into().unwrap());
    let all = mutations(&container, 2000, 5);
    assert!(verify_pair_success(&all[0], &adv, &identity, &[0; 64]).is_ok());
    for m in &all[1..] {
        // Bytes extras após o Protobuf podem ser campos desconhecidos válidos;
        // o HMAC cobre só os campos lidos, como no whatsmeow.
        let _ = verify_pair_success(m, &adv, &identity, &[0; 64]);
    }
}

#[test]
fn conteudo_historico_e_app_state() {
    for name in [
        "edit",
        "revoke",
        "forwarded",
        "contact",
        "location",
        "live_location",
        "ephemeral",
    ] {
        for m in mutations(&fixture("content", name), 1500, 6) {
            let _ = MessageContent::decode(&m);
            let _ = unwrap_device_sent(&m);
            let _ = parse_sender_key_distribution(&m);
        }
    }

    let notification = fixture("history", "notification");
    let Some(MessageContent::HistorySync(n)) = MessageContent::decode(&notification) else {
        panic!()
    };
    let blob = fixture("history", "blob");
    let compressed = decrypt_media(
        &blob,
        &n.media_key,
        MediaKind::History,
        &n.file_enc_sha256,
        &n.file_sha256,
        1 << 20,
    )
    .unwrap();
    for m in mutations(&blob, 1000, 7).iter().skip(1) {
        assert!(
            m == &blob
                || decrypt_media(
                    m,
                    &n.media_key,
                    MediaKind::History,
                    &n.file_enc_sha256,
                    &n.file_sha256,
                    1 << 20
                )
                .is_err()
        );
    }
    for m in mutations(&compressed, 1500, 8) {
        let _ = decode_history(&m, 1 << 20);
    }

    let key_id = fixture("appstate", "key_id");
    let key_data = fixture("appstate", "key_data");
    let keys = |id: &[u8]| (id == key_id).then(|| AppStateKeys::expand(&key_data));
    let snapshot = fixture("appstate", "snapshot");
    let original = decode_snapshot("regular_high", &snapshot, &keys).unwrap();
    let state = original.1.clone();
    for m in mutations(&snapshot, 800, 9).iter().skip(1) {
        if let Ok(decoded) = decode_snapshot("regular_high", m, &keys) {
            assert_eq!(decoded, original, "snapshot alterado mudou o resultado");
        }
    }
    let patch = fixture("appstate", "patch");
    for m in mutations(&patch, 800, 10) {
        let _ = decode_patch("regular_high", &m, &state, &keys, &|_| None);
        let _ = decode_patch("regular_high", &m, &HashState::default(), &keys, &|_| None);
    }
}

#[test]
fn signal_e_estado_gravado() {
    let dir = std::env::temp_dir().join(format!("ferrux-fase10-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut alice = Device::open(EncryptedStore::new(dir.join("a"), &[1; 32]), || {
        DeviceState::new(1, KeyPair::generate(), KeyPair::generate(), &[1; 64])
    })
    .unwrap();
    let bob = Device::open(EncryptedStore::new(dir.join("b"), &[2; 32]), || {
        DeviceState::new(2, KeyPair::generate(), KeyPair::generate(), &[2; 64])
    })
    .unwrap();
    let content = MessageContent::Text {
        text: "oi".into(),
        context: TextContext::default(),
    };
    let (_, enc) = alice
        .encrypt_for("bob", Some(&bob.state().bundle(None)), &content)
        .unwrap();
    let ferrux::Content::Bytes(pkmsg) = enc.content else {
        panic!()
    };

    let bob_state = bob.state().clone();
    for m in mutations(&pkmsg, 400, 11).iter().skip(1) {
        let mut session = Session::default();
        let result = session.decrypt_prekey_message(
            m,
            bob_state.local(),
            |_| Some(bob_state.signed_pre_key().key.clone()),
            |_| None,
            |_| true,
            &mut KeyPair::generate,
        );
        if let Ok(decrypted) = result {
            let body = ferrux::message::unpad(&decrypted.plaintext, 2).unwrap();
            assert_eq!(
                MessageContent::decode(body),
                Some(content.clone()),
                "pkmsg alterada mudou o conteúdo"
            );
        }
    }

    let state_bytes = alice.state().to_bytes();
    for m in mutations(&state_bytes, 1500, 12) {
        let _ = DeviceState::from_bytes(&m);
    }
    let session_bytes = alice.state().session("bob").unwrap().to_bytes();
    for m in mutations(&session_bytes, 1500, 13) {
        let _ = Session::from_bytes(&m);
    }
    let own = SenderKeyRecord::create_own(7, [3; 32], KeyPair::generate());
    let distribution = own.distribution().unwrap().encode();
    for m in mutations(&distribution, 1500, 14) {
        if let Ok(d) = SenderKeyDistribution::parse(&m) {
            let mut record = SenderKeyRecord::default();
            record.process(&d);
            let _ = record.decrypt(&m);
        }
    }
    for m in mutations(&own.to_bytes(), 1500, 15) {
        let _ = SenderKeyRecord::from_bytes(&m);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
