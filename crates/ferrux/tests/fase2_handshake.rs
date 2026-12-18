//! Handshake completo (transporte + Protobuf + Noise + certificado) contra um
//! servidor `wss://` local que reproduz os bytes gerados pelo whatsmeow
//! (`fixtures/whatsmeow_noise_wa.tsv`). O Protobuf esperado é montado à mão,
//! sem o prost, para não testar o codificador contra ele mesmo.

mod common;

use std::time::Duration;

use common::{accept, config, server};
use ferrux::{
    CertError, FrameTransport, HandshakeError, HandshakeParams, KeyPair, WA_CONN_HEADER,
    perform_handshake,
};
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn field(file: &'static str, name: &str) -> Vec<u8> {
    unhex(
        file.lines()
            .find_map(|l| l.strip_prefix(name).and_then(|r| r.strip_prefix('\t')))
            .unwrap(),
    )
}

fn noise(name: &str) -> Vec<u8> {
    field(include_str!("fixtures/whatsmeow_noise_wa.tsv"), name)
}

fn cert_root() -> [u8; 32] {
    field(
        include_str!("fixtures/whatsmeow_cert_chain.tsv"),
        "root_public",
    )
    .try_into()
    .unwrap()
}

/// Campo Protobuf de tipo bytes (wire type 2) com tamanho de um byte.
fn pb(tag: u8, bytes: &[u8]) -> Vec<u8> {
    assert!(bytes.len() < 128);
    let mut out = vec![tag << 3 | 2, bytes.len() as u8];
    out.extend_from_slice(bytes);
    out
}

/// Quadro com prefixo de 3 bytes.
fn framed(payload: &[u8]) -> Vec<u8> {
    let mut out = (payload.len() as u32).to_be_bytes()[1..].to_vec();
    out.extend_from_slice(payload);
    out
}

fn params(now_unix: u64) -> HandshakeParams<'static> {
    HandshakeParams {
        prologue: &WA_CONN_HEADER,
        noise_key: KeyPair::from_secret_bytes(noise("client_static").try_into().unwrap()),
        ephemeral: KeyPair::from_secret_bytes(noise("client_ephemeral").try_into().unwrap()),
        client_payload: Box::leak(noise("client_payload").into_boxed_slice()),
        cert_root: cert_root(),
        now_unix,
        response_timeout: Duration::from_secs(20),
    }
}

const NOW: u64 = 1_800_000_000;

fn server_hello(static_cipher: &[u8]) -> Vec<u8> {
    let mut hello = pb(1, &noise("server_ephemeral_public"));
    hello.extend(pb(2, static_cipher));
    // A carga (cadeia de certificados) passa de 127 bytes: tamanho em varint de 2 bytes.
    let cert = noise("server_hello_payload");
    hello.extend([
        3 << 3 | 2,
        (cert.len() as u8) | 0x80,
        (cert.len() >> 7) as u8,
    ]);
    hello.extend(cert);
    let mut message = vec![3 << 3 | 2];
    let len = hello.len();
    message.extend([(len as u8) | 0x80, (len >> 7) as u8]);
    message.extend(hello);
    message
}

#[tokio::test]
async fn handshake_completo_com_bytes_do_whatsmeow() {
    let server = server(&["localhost"]).await;
    let config = config(&server);
    let client = tokio::spawn(async move {
        let mut transport = FrameTransport::connect(&config, WA_CONN_HEADER.to_vec())
            .await
            .unwrap();
        let mut noise_transport = perform_handshake(&mut transport, params(NOW))
            .await
            .unwrap();
        // Primeiro quadro cifrado do cliente e primeiro do servidor.
        let plain = b"quadro do cliente 0";
        transport
            .send_frame(&noise_transport.encrypt(plain).unwrap())
            .await
            .unwrap();
        let incoming = transport.recv_frame().await.unwrap();
        noise_transport.decrypt(&incoming).unwrap()
    });

    let (mut ws, _) = accept(&server).await;
    // ClientHello: introdução + quadro { clientHello(2) { ephemeral(1) } }.
    let eph = KeyPair::from_secret_bytes(noise("client_ephemeral").try_into().unwrap());
    let mut expected = WA_CONN_HEADER.to_vec();
    expected.extend(framed(&pb(2, &pb(1, eph.public()))));
    assert_eq!(
        &ws.next().await.unwrap().unwrap().into_data()[..],
        &expected[..]
    );

    ws.send(Message::Binary(
        framed(&server_hello(&noise("server_hello_static"))).into(),
    ))
    .await
    .unwrap();

    // ClientFinish(4) { static(1), payload(2) } com os mesmos bytes do whatsmeow.
    let mut finish = pb(1, &noise("client_finish_static"));
    finish.extend(pb(2, &noise("client_finish_payload")));
    let expected = framed(&pb(4, &finish));
    assert_eq!(
        &ws.next().await.unwrap().unwrap().into_data()[..],
        &expected[..]
    );

    let first = ws.next().await.unwrap().unwrap().into_data();
    assert_eq!(&first[..], &framed(&noise("client_frame_cipher"))[..]);
    ws.send(Message::Binary(
        framed(&noise("server_frame_cipher")).into(),
    ))
    .await
    .unwrap();
    assert_eq!(client.await.unwrap(), noise("server_frame_plain"));
}

/// Roda o lado cliente contra um servidor que responde `reply` ao ClientHello.
async fn handshake_against(reply: Option<Vec<u8>>, now: u64) -> (HandshakeError, Option<Vec<u8>>) {
    let server = server(&["localhost"]).await;
    let config = config(&server);
    let client = tokio::spawn(async move {
        let mut transport = FrameTransport::connect(&config, WA_CONN_HEADER.to_vec())
            .await
            .unwrap();
        let mut p = params(now);
        p.response_timeout = Duration::from_millis(300);
        perform_handshake(&mut transport, p).await.unwrap_err()
    });
    let (mut ws, _) = accept(&server).await;
    ws.next().await.unwrap().unwrap();
    if let Some(reply) = reply {
        ws.send(Message::Binary(framed(&reply).into()))
            .await
            .unwrap();
    }
    let err = client.await.unwrap();
    // O que o cliente mandou depois do erro (não deveria haver ClientFinish).
    let after = tokio::time::timeout(Duration::from_millis(100), ws.next())
        .await
        .ok()
        .flatten()
        .and_then(|m| m.ok())
        .filter(|m| m.is_binary())
        .map(|m| m.into_data().to_vec());
    (err, after)
}

#[tokio::test]
async fn certificado_expirado_impede_o_client_finish() {
    let (err, after) = handshake_against(
        Some(server_hello(&noise("server_hello_static"))),
        2_100_000_000,
    )
    .await;
    assert!(
        matches!(err, HandshakeError::Cert(CertError::Expired)),
        "{err:?}"
    );
    assert_eq!(after, None);
}

#[tokio::test]
async fn server_hello_adulterado_impede_o_client_finish() {
    let mut bad = noise("server_hello_static");
    bad[0] ^= 1;
    let (err, after) = handshake_against(Some(server_hello(&bad)), NOW).await;
    assert!(
        matches!(
            err,
            HandshakeError::Noise(ferrux::NoiseError::Authentication)
        ),
        "{err:?}"
    );
    assert_eq!(after, None);
}

#[tokio::test]
async fn resposta_malformada_ou_ausente() {
    let (err, _) = handshake_against(Some(vec![0xFF, 0x01]), NOW).await;
    assert!(
        matches!(err, HandshakeError::MalformedServerHello),
        "{err:?}"
    );
    // ServerHello sem a carga.
    let partial = pb(3, &pb(1, &noise("server_ephemeral_public")));
    let (err, _) = handshake_against(Some(partial), NOW).await;
    assert!(
        matches!(err, HandshakeError::MalformedServerHello),
        "{err:?}"
    );
    let (err, _) = handshake_against(None, NOW).await;
    assert!(matches!(err, HandshakeError::Timeout), "{err:?}");
}
