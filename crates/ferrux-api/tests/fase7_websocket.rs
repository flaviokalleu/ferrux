//! WebSocket de eventos (`/v1/events`) num servidor TCP real: cada cliente
//! só recebe os próprios eventos; sem chave, 401; sem escopo, 403; HTTP
//! comum, 422; quem atrasa é desconectado com 1013.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::Request;
use ferrux_api::config::{ApiKey, Config, Scope};
use ferrux_api::router;
use ferrux_api::state::AppState;
use futures_util::StreamExt;
use serde_json::Value;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tower::ServiceExt;

async fn serve() -> (Arc<AppState>, std::net::SocketAddr) {
    let config = Config {
        keys: vec![
            ApiKey::from_secret(
                "chave-a",
                "cliente-a",
                &[Scope::MessagesWrite, Scope::MessagesRead],
            ),
            ApiKey::from_secret("chave-b", "cliente-b", &[Scope::MessagesRead]),
            ApiKey::from_secret("so-escrita", "cliente-a", &[Scope::MessagesWrite]),
        ],
        rate_per_minute: 1000,
        quota_messages: 1000,
        webhook: None,
    };
    let state = Arc::new(AppState::new(config));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = router(state.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (state, addr)
}

type Socket = tokio_tungstenite::WebSocketStream<TcpStream>;

async fn connect(addr: std::net::SocketAddr, key: Option<&str>) -> Result<Socket, u16> {
    let mut request = format!("ws://{addr}/v1/events")
        .into_client_request()
        .unwrap();
    if let Some(key) = key {
        request
            .headers_mut()
            .insert("authorization", format!("Bearer {key}").parse().unwrap());
    }
    let stream = TcpStream::connect(addr).await.unwrap();
    match tokio_tungstenite::client_async(request, stream).await {
        Ok((socket, _)) => Ok(socket),
        Err(tokio_tungstenite::tungstenite::Error::Http(response)) => {
            Err(response.status().as_u16())
        }
        Err(other) => panic!("{other}"),
    }
}

async fn post(state: &Arc<AppState>, key: &str, text: &str) -> Value {
    let request = Request::post("/v1/messages")
        .header("authorization", format!("Bearer {key}"))
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({ "to": "5511900000001", "text": text }).to_string(),
        ))
        .unwrap();
    let response = router(state.clone()).oneshot(request).await.unwrap();
    assert_eq!(response.status(), 201);
    serde_json::from_slice(
        &axum::body::to_bytes(response.into_body(), 1 << 16)
            .await
            .unwrap(),
    )
    .unwrap()
}

async fn next_text(socket: &mut Socket) -> Option<Value> {
    match tokio::time::timeout(Duration::from_millis(300), socket.next()).await {
        Ok(Some(Ok(Message::Text(text)))) => Some(serde_json::from_str(&text).unwrap()),
        _ => None,
    }
}

#[tokio::test]
async fn eventos_chegam_so_ao_proprio_cliente() {
    let (state, addr) = serve().await;
    assert_eq!(connect(addr, None).await.err(), Some(401));
    assert_eq!(connect(addr, Some("errada")).await.err(), Some(401));
    assert_eq!(connect(addr, Some("so-escrita")).await.err(), Some(403));
    let plain = Request::get("/v1/events")
        .header("authorization", "Bearer chave-a")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        router(state.clone()).oneshot(plain).await.unwrap().status(),
        422
    );

    let mut a = connect(addr, Some("chave-a")).await.unwrap();
    let mut b = connect(addr, Some("chave-b")).await.unwrap();
    let created = post(&state, "chave-a", "olá").await;
    let event = next_text(&mut a).await.expect("evento do cliente A");
    assert_eq!(event["type"], "message.queued");
    assert_eq!(event["tenant"], "cliente-a");
    assert_eq!(event["data"]["id"], created["id"]);
    assert!(
        event["data"].get("text").is_none(),
        "o texto não vai no evento"
    );
    assert!(next_text(&mut b).await.is_none(), "B não vê eventos de A");
}

#[tokio::test]
async fn assinante_atrasado_e_desconectado() {
    let (state, addr) = serve().await;
    let mut a = connect(addr, Some("chave-a")).await.unwrap();
    // Sem ler nada, o canal transborda: a conexão fecha com 1013 depois do que coube.
    for i in 0..400 {
        post(&state, "chave-a", &format!("m{i}")).await;
    }
    let mut received = 0;
    let close = loop {
        match tokio::time::timeout(Duration::from_secs(5), a.next())
            .await
            .unwrap()
        {
            Some(Ok(Message::Text(_))) => received += 1,
            Some(Ok(Message::Close(frame))) => break frame,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(close.map(|f| f.code), Some(CloseCode::Again));
    assert!(received < 400, "recebeu {received}");
}
