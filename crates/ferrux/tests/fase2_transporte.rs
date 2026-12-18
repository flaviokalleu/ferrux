//! Transporte WebSocket + TLS contra um servidor `wss://` local, com
//! certificado autoassinado criado no teste. Não usa a rede do WhatsApp.

mod common;

use std::time::Duration;

use common::{accept, config, server};
use ferrux::{FrameError, FrameTransport, TransportConfig, TransportError, WA_ORIGIN};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

const INTRO: &[u8] = &[b'W', b'A', 6, 3];

#[tokio::test]
async fn envia_com_cabecalho_e_remonta_quadros_recebidos() {
    let server = server(&["localhost"]).await;
    let config = config(&server);
    let client = tokio::spawn(async move {
        let mut transport = FrameTransport::connect(&config, INTRO.to_vec())
            .await
            .unwrap();
        transport.send_frame(&[0xAA, 0xBB]).await.unwrap();
        transport.send_frame(&[0xCC]).await.unwrap();
        let mut frames = Vec::new();
        for _ in 0..3 {
            frames.push(transport.recv_frame().await.unwrap());
        }
        let end = transport.recv_frame().await;
        (frames, end)
    });

    let (mut ws, origin) = accept(&server).await;
    assert_eq!(origin.as_deref(), Some(WA_ORIGIN));
    // Primeiro quadro com o cabeçalho de introdução; o segundo sem.
    let first = ws.next().await.unwrap().unwrap().into_data();
    assert_eq!(&first[..], &[b'W', b'A', 6, 3, 0, 0, 2, 0xAA, 0xBB]);
    let second = ws.next().await.unwrap().unwrap().into_data();
    assert_eq!(&second[..], &[0, 0, 1, 0xCC]);

    // Dois quadros numa mensagem e um terceiro dividido em duas.
    ws.send(Message::Binary(vec![0, 0, 1, 1, 0, 0, 2, 2, 2].into()))
        .await
        .unwrap();
    ws.send(Message::Binary(vec![0, 0].into())).await.unwrap();
    ws.send(Message::Binary(vec![3, 3, 3, 3].into()))
        .await
        .unwrap();
    ws.close(None).await.unwrap();

    let (frames, end) = client.await.unwrap();
    assert_eq!(frames, vec![vec![1], vec![2, 2], vec![3, 3, 3]]);
    assert!(matches!(end, Err(TransportError::Closed)), "{end:?}");
}

#[tokio::test]
async fn fim_no_meio_de_um_quadro_e_erro_identificavel() {
    let server = server(&["localhost"]).await;
    let config = config(&server);
    let client = tokio::spawn(async move {
        let mut transport = FrameTransport::connect(&config, INTRO.to_vec())
            .await
            .unwrap();
        transport.recv_frame().await
    });
    let (mut ws, _) = accept(&server).await;
    ws.send(Message::Binary(vec![0, 0, 5, 1, 2].into()))
        .await
        .unwrap();
    ws.close(None).await.unwrap();
    let result = client.await.unwrap();
    assert!(
        matches!(
            result,
            Err(TransportError::Frame(FrameError::UnexpectedEof {
                buffered: 5
            }))
        ),
        "{result:?}"
    );
}

#[tokio::test]
async fn certificado_nao_confiavel_e_recusado() {
    let server = server(&["localhost"]).await;
    // Raízes públicas padrão não incluem o certificado autoassinado.
    let config = TransportConfig {
        url: server.url.clone(),
        ..TransportConfig::default()
    };
    let client =
        tokio::spawn(async move { FrameTransport::connect(&config, INTRO.to_vec()).await });
    let (tcp, _) = server.listener.accept().await.unwrap();
    let _ = server.acceptor.accept(tcp).await;
    let result = client.await.unwrap();
    assert!(
        matches!(result, Err(TransportError::WebSocket(_))),
        "{result:?}"
    );
}

#[tokio::test]
async fn nome_do_servidor_diferente_e_recusado() {
    let server = server(&["outro.exemplo"]).await;
    let config = config(&server);
    let client =
        tokio::spawn(async move { FrameTransport::connect(&config, INTRO.to_vec()).await });
    let (tcp, _) = server.listener.accept().await.unwrap();
    let _ = server.acceptor.accept(tcp).await;
    let result = client.await.unwrap();
    assert!(
        matches!(result, Err(TransportError::WebSocket(_))),
        "{result:?}"
    );
}

#[tokio::test]
async fn url_sem_tls_e_recusada() {
    let config = TransportConfig {
        url: "ws://localhost:1/ws/chat".into(),
        ..TransportConfig::default()
    };
    let result = FrameTransport::connect(&config, INTRO.to_vec()).await;
    assert!(
        matches!(result, Err(TransportError::InsecureUrl)),
        "{result:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn prazo_de_conexao_esgotado() {
    // Aceita o TCP e nunca responde ao TLS; o relógio pausado avança sozinho.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let _server = tokio::spawn(async move {
        let (_tcp, _) = listener.accept().await.unwrap();
        std::future::pending::<()>().await;
    });
    let config = TransportConfig {
        url: format!("wss://localhost:{port}/ws/chat"),
        connect_timeout: Duration::from_secs(5),
        ..TransportConfig::default()
    };
    let result = FrameTransport::connect(&config, INTRO.to_vec()).await;
    assert!(
        matches!(result, Err(TransportError::ConnectTimeout)),
        "{result:?}"
    );
}
