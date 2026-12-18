//! Handshake Noise XX contra vetores independentes:
//! - cacophony (domínio público): Noise_XX_25519_AESGCM_SHA256 padrão, com cargas;
//! - transcrição gerada pelo código do whatsmeow: a variante do WhatsApp.

use ferrux::{ClientHandshake, KeyPair, NoiseError, TAG_LEN};

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// Lê um arquivo `campo<TAB>hex[<TAB>hex]`, ignorando comentários.
fn fields(text: &'static str) -> Vec<(&'static str, Vec<Vec<u8>>)> {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let mut parts = line.split('\t');
            (parts.next().unwrap(), parts.map(unhex).collect())
        })
        .collect()
}

fn get(fields: &[(&str, Vec<Vec<u8>>)], name: &str) -> Vec<u8> {
    fields.iter().find(|(k, _)| *k == name).unwrap().1[0].clone()
}

fn secret(bytes: Vec<u8>) -> KeyPair {
    KeyPair::from_secret_bytes(bytes.try_into().unwrap())
}

#[test]
fn vetor_cacophony_xx_padrao() {
    let v = fields(include_str!(
        "fixtures/cacophony_xx_25519_aesgcm_sha256.tsv"
    ));
    let msgs: Vec<_> = v
        .iter()
        .filter(|(k, _)| *k == "msg")
        .map(|(_, m)| m.clone())
        .collect();

    let (hello, msg0) = ClientHandshake::start(
        &get(&v, "init_prologue"),
        secret(get(&v, "init_static")),
        secret(get(&v, "init_ephemeral")),
        Some(&msgs[0][0]),
    );
    assert_eq!(msg0, msgs[0][1]);

    // Mensagem 2: e (32) || s cifrada (32 + 16) || carga cifrada.
    let m1 = &msgs[1][1];
    let (finish, server) = hello
        .read_server_hello(
            &m1[..32],
            &m1[32..32 + 32 + TAG_LEN],
            &m1[32 + 32 + TAG_LEN..],
        )
        .unwrap();
    assert_eq!(server.payload, msgs[1][0]);
    assert_eq!(
        &server.server_static,
        secret(get(&v, "resp_static")).public()
    );

    let (client_finish, mut transport) = finish.write_client_finish(&msgs[2][0]).unwrap();
    let mut m2 = client_finish.encrypted_static;
    m2.extend(client_finish.encrypted_payload);
    assert_eq!(m2, msgs[2][1]);
    assert_eq!(
        transport.handshake_hash().as_slice(),
        get(&v, "handshake_hash")
    );

    // Depois do handshake as mensagens alternam: ímpares do respondedor.
    for (i, msg) in msgs.iter().enumerate().skip(3) {
        if i % 2 == 1 {
            assert_eq!(transport.decrypt(&msg[1]).unwrap(), msg[0], "mensagem {i}");
        } else {
            assert_eq!(transport.encrypt(&msg[0]).unwrap(), msg[1], "mensagem {i}");
        }
    }
}

struct Wa {
    v: Vec<(&'static str, Vec<Vec<u8>>)>,
}

impl Wa {
    fn load() -> Self {
        Self {
            v: fields(include_str!("fixtures/whatsmeow_noise_wa.tsv")),
        }
    }

    fn get(&self, name: &str) -> Vec<u8> {
        get(&self.v, name)
    }

    fn all(&self, name: &str) -> Vec<Vec<u8>> {
        self.v
            .iter()
            .filter(|(k, _)| *k == name)
            .map(|(_, m)| m[0].clone())
            .collect()
    }

    fn start(&self) -> ferrux::AwaitingServerHello {
        let (hello, msg) = ClientHandshake::start(
            &self.get("prologue"),
            secret(self.get("client_static")),
            secret(self.get("client_ephemeral")),
            None,
        );
        assert_eq!(&msg[..], secret(self.get("client_ephemeral")).public());
        hello
    }
}

#[test]
fn vetor_whatsmeow_handshake_do_whatsapp() {
    let wa = Wa::load();
    let (finish, server) = wa
        .start()
        .read_server_hello(
            &wa.get("server_ephemeral_public"),
            &wa.get("server_hello_static"),
            &wa.get("server_hello_payload"),
        )
        .unwrap();
    assert_eq!(
        server.server_static.as_slice(),
        wa.get("server_static_public")
    );
    assert_eq!(server.payload, wa.get("cert"));

    let (client_finish, mut transport) = finish
        .write_client_finish(&wa.get("client_payload"))
        .unwrap();
    assert_eq!(
        client_finish.encrypted_static,
        wa.get("client_finish_static")
    );
    assert_eq!(
        client_finish.encrypted_payload,
        wa.get("client_finish_payload")
    );

    for (plain, cipher) in wa
        .all("client_frame_plain")
        .iter()
        .zip(wa.all("client_frame_cipher"))
    {
        assert_eq!(&transport.encrypt(plain).unwrap(), &cipher);
    }
    assert_eq!(
        transport.decrypt(&wa.get("server_frame_cipher")).unwrap(),
        wa.get("server_frame_plain")
    );
}

#[test]
fn server_hello_adulterado_e_rejeitado() {
    let wa = Wa::load();
    let parts = [
        wa.get("server_ephemeral_public"),
        wa.get("server_hello_static"),
        wa.get("server_hello_payload"),
    ];
    for part in 0..3 {
        for i in 0..parts[part].len() {
            let mut bad = parts.clone();
            bad[part][i] ^= 0x01;
            let result = wa.start().read_server_hello(&bad[0], &bad[1], &bad[2]);
            assert!(result.is_err(), "parte {part} byte {i}");
        }
    }
}

#[test]
fn quadro_de_transporte_adulterado_nao_avanca_o_contador() {
    let wa = Wa::load();
    let (finish, _) = wa
        .start()
        .read_server_hello(
            &wa.get("server_ephemeral_public"),
            &wa.get("server_hello_static"),
            &wa.get("server_hello_payload"),
        )
        .unwrap();
    let (_, mut transport) = finish
        .write_client_finish(&wa.get("client_payload"))
        .unwrap();
    let mut bad = wa.get("server_frame_cipher");
    *bad.last_mut().unwrap() ^= 0x80;
    assert_eq!(transport.decrypt(&bad), Err(NoiseError::Authentication));
    // Reenvio do mesmo quadro válido depois da falha ainda decifra (contador intacto),
    // e a repetição seguinte falha: proteção contra replay pelo contador.
    let good = wa.get("server_frame_cipher");
    assert_eq!(
        transport.decrypt(&good).unwrap(),
        wa.get("server_frame_plain")
    );
    assert_eq!(transport.decrypt(&good), Err(NoiseError::Authentication));
}

#[test]
fn chaves_publicas_invalidas() {
    let wa = Wa::load();
    let short = wa.start().read_server_hello(&[9; 31], &[], &[]);
    assert_eq!(short.err(), Some(NoiseError::InvalidPublicKey { len: 31 }));
    // Ponto de ordem baixa (zero) anula o Diffie-Hellman.
    let zero = wa
        .start()
        .read_server_hello(&[0; 32], &wa.get("server_hello_static"), &[]);
    assert_eq!(zero.err(), Some(NoiseError::WeakPublicKey));
}

#[test]
fn debug_nao_expoe_segredos() {
    let key = KeyPair::from_secret_bytes([7; 32]);
    assert_eq!(format!("{key:?}"), "KeyPair(..)");
}
