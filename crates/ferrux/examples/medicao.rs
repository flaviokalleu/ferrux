//! Medição local das operações de CPU do Ferrux (fase 9). Não abre rede.
//!
//! `cargo run --release -p ferrux --example medicao`
//!
//! Para cada operação: latência p50/p95/p99/p99,9 e vazão em um núcleo. As
//! repetições e o aquecimento são fixos para que execuções sejam comparáveis.

use std::hint::black_box;
use std::time::{Duration, Instant};

use ferrux::device::{Device, DeviceState};
use ferrux::media::{MediaKind, decrypt_media, encrypt_media};
use ferrux::message::{MessageContent, TextContext, message_stanza};
use ferrux::store::EncryptedStore;
use ferrux::{AttrValue, Content, Jid, KeyPair, Node, decode_node, encode_node};

const WARMUP: usize = 200;

fn measure(name: &str, iterations: usize, mut op: impl FnMut()) {
    for _ in 0..WARMUP.min(iterations) {
        op();
    }
    let mut samples: Vec<Duration> = (0..iterations)
        .map(|_| {
            let start = Instant::now();
            op();
            start.elapsed()
        })
        .collect();
    samples.sort();
    let at = |q: f64| samples[((samples.len() as f64 * q) as usize).min(samples.len() - 1)];
    let total: Duration = samples.iter().sum();
    println!(
        "{name:<34} n={iterations:>6}  p50={:>9.1?}  p95={:>9.1?}  p99={:>9.1?}  p99.9={:>9.1?}  {:>10.0} op/s",
        at(0.50),
        at(0.95),
        at(0.99),
        at(0.999),
        iterations as f64 / total.as_secs_f64()
    );
}

fn device(dir: &std::path::Path, name: &str, seed: u8) -> Device {
    Device::open(EncryptedStore::new(dir.join(name), &[seed; 32]), || {
        DeviceState::new(
            u32::from(seed),
            KeyPair::generate(),
            KeyPair::generate(),
            &[seed; 64],
        )
    })
    .expect("estado local")
}

fn main() {
    // Em disco real (não tmpfs) para que o fsync seja medido de verdade.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/medicao")
        .join(std::process::id().to_string());
    std::fs::create_dir_all(&dir).expect("diretório temporário");
    let to = Jid::Pair {
        user: Some("5511900000002".into()),
        server: "s.whatsapp.net".into(),
    };
    let content = MessageContent::Text {
        text: "mensagem de teste de tamanho típico".into(),
        context: TextContext::default(),
    };

    let stanza = message_stanza(
        "3EB0ABCDEF0123456789",
        to.clone(),
        content.stanza_type(),
        None,
        vec![],
        Some(vec![7; 160]),
    );
    let encoded = encode_node(&stanza).expect("codifica");
    measure("nó binário: codificar", 100_000, || {
        drop(black_box(encode_node(black_box(&stanza))))
    });
    measure("nó binário: decodificar", 100_000, || {
        drop(black_box(decode_node(black_box(&encoded))))
    });

    measure("X25519: gerar par", 20_000, || {
        drop(black_box(KeyPair::generate()))
    });

    // Signal 1:1 com sessão já estabelecida (mensagens `msg`), sem gravação.
    let mut alice = device(&dir, "a.bin", 1);
    let bob = device(&dir, "b.bin", 2);
    let bundle = bob.state().bundle(None);
    alice
        .encrypt_for("bob", Some(&bundle), &content)
        .expect("primeira cifra");
    measure("Signal: cifrar e gravar estado", 2_000, || {
        drop(black_box(alice.encrypt_for("bob", None, &content)));
    });

    let state_bytes = alice.state().to_bytes();
    measure("estado do dispositivo: serializar", 20_000, || {
        drop(black_box(alice.state().to_bytes()))
    });
    measure("estado do dispositivo: ler", 20_000, || {
        drop(black_box(DeviceState::from_bytes(&state_bytes)))
    });
    let store = EncryptedStore::new(dir.join("s.bin"), &[3; 32]);
    measure("estado cifrado: gravar (fsync)", 300, || {
        store.save(&state_bytes).expect("grava")
    });
    measure("estado cifrado: ler", 5_000, || {
        drop(black_box(store.load()))
    });

    let media = vec![0x5A; 1 << 20];
    let key = [4; 32];
    let encrypted = encrypt_media(&media, &key, MediaKind::Image);
    measure("referência: SHA-256 de 1 MiB", 300, || {
        black_box(<sha2::Sha256 as sha2::Digest>::digest(black_box(&media)));
    });
    measure("mídia 1 MiB: cifrar", 300, || {
        drop(black_box(encrypt_media(&media, &key, MediaKind::Image)))
    });
    measure("mídia 1 MiB: decifrar e conferir", 300, || {
        drop(black_box(decrypt_media(
            &encrypted.data,
            &key,
            MediaKind::Image,
            &encrypted.file_enc_sha256,
            &encrypted.file_sha256,
            2 << 20,
        )))
    });

    let ping = Node {
        tag: "iq".into(),
        attrs: vec![("type".into(), AttrValue::Text("get".into()))],
        content: Content::None,
    };
    measure("nó binário: iq mínimo", 100_000, || {
        drop(black_box(encode_node(black_box(&ping))))
    });
    let _ = std::fs::remove_dir_all(&dir);
}
