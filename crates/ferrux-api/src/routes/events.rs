//! `GET /v1/events`: WebSocket com os eventos do próprio cliente (os mesmos
//! do webhook), em JSON. Assinante atrasado demais é desconectado com o
//! código 1013 e deve reconectar.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use hyper_util::rt::TokioIo;
use tokio::sync::broadcast::error::RecvError;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::frame::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};

use crate::auth::Caller;
use crate::config::Scope;
use crate::error::ApiError;
use crate::state::AppState;
use crate::webhook::WebhookEvent;

/// Quadros recebidos do cliente são só controle; nada grande é aceito.
const MAX_INCOMING_FRAME: usize = 4096;

fn header_has(headers: &HeaderMap, name: header::HeaderName, token: &str) -> bool {
    headers
        .get_all(name)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|t| t.trim().eq_ignore_ascii_case(token))
}

pub async fn events(
    caller: Caller,
    State(state): State<Arc<AppState>>,
    request: Request,
) -> Result<Response, ApiError> {
    caller.require(Scope::MessagesRead)?;
    let headers = request.headers();
    let key = headers
        .get(header::SEC_WEBSOCKET_KEY)
        .filter(|_| header_has(headers, header::CONNECTION, "upgrade"))
        .filter(|_| header_has(headers, header::UPGRADE, "websocket"))
        .filter(|_| {
            headers
                .get(header::SEC_WEBSOCKET_VERSION)
                .is_some_and(|v| v == "13")
        })
        .ok_or_else(|| ApiError::invalid("esperado um pedido de WebSocket (versão 13)"))?;
    let accept = derive_accept_key(key.as_bytes());
    // Assina antes de responder: nenhum evento posterior ao 101 se perde.
    let receiver = state.events.subscribe();
    let tenant = caller.tenant;
    tokio::spawn(async move {
        let Ok(upgraded) = hyper::upgrade::on(request).await else {
            return;
        };
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_INCOMING_FRAME))
            .max_frame_size(Some(MAX_INCOMING_FRAME));
        let socket =
            WebSocketStream::from_raw_socket(TokioIo::new(upgraded), Role::Server, Some(config))
                .await;
        pump(socket, receiver, &tenant).await;
    });
    Ok((
        StatusCode::SWITCHING_PROTOCOLS,
        [
            (header::UPGRADE, "websocket".to_owned()),
            (header::CONNECTION, "Upgrade".to_owned()),
            (header::SEC_WEBSOCKET_ACCEPT, accept),
        ],
    )
        .into_response())
}

async fn pump<S>(
    mut socket: WebSocketStream<S>,
    mut receiver: tokio::sync::broadcast::Receiver<WebhookEvent>,
    tenant: &str,
) where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    loop {
        tokio::select! {
            incoming = socket.next() => match incoming {
                // Ping recebe pong automático; o resto do cliente é ignorado.
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => {}
            },
            event = receiver.recv() => match event {
                Ok(event) if event.tenant == tenant => {
                    let Ok(json) = serde_json::to_string(&event) else { continue };
                    if socket.send(Message::text(json)).await.is_err() {
                        return;
                    }
                }
                Ok(_) => {}
                Err(RecvError::Lagged(_)) => {
                    let frame = CloseFrame { code: CloseCode::Again, reason: "eventos perdidos; reconecte".into() };
                    let _ = socket.close(Some(frame)).await;
                    return;
                }
                Err(RecvError::Closed) => return,
            },
        }
    }
}
