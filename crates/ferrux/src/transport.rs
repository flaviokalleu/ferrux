//! Transporte WebSocket com TLS para os quadros do WhatsApp.
//!
//! URL, cabeçalho `Origin` e limite de leitura confirmados em whatsmeow
//! `socket/constants.go` e `socket/framesocket.go` (`SetReadLimit(FrameMaxSize)`).
//! Só `wss://` é aceito; o certificado e o nome do servidor são validados pelo
//! rustls contra as raízes configuradas.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rustls::{ClientConfig, RootCertStore};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};

use crate::frame::{FrameError, FrameReader, PROTOCOL_MAX_FRAME_LEN, encode_frame};

/// Endpoint WebSocket do WhatsApp Web multidispositivo.
pub const WA_WEBSOCKET_URL: &str = "wss://web.whatsapp.com/ws/chat";
/// `Origin` enviado pelo cliente web (whatsmeow `socket.Origin`).
pub const WA_ORIGIN: &str = "https://web.whatsapp.com";

/// Configuração da conexão.
#[derive(Clone)]
pub struct TransportConfig {
    pub url: String,
    pub origin: String,
    /// Raízes confiáveis para o certificado TLS do servidor.
    pub roots: Arc<RootCertStore>,
    /// Prazo para TCP, TLS e o upgrade WebSocket juntos.
    pub connect_timeout: Duration,
}

impl Default for TransportConfig {
    fn default() -> Self {
        let roots = RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        Self {
            url: WA_WEBSOCKET_URL.to_owned(),
            origin: WA_ORIGIN.to_owned(),
            roots: Arc::new(roots),
            connect_timeout: Duration::from_secs(20),
        }
    }
}

impl fmt::Debug for TransportConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransportConfig")
            .field("url", &self.url)
            .field("roots", &self.roots.len())
            .field("connect_timeout", &self.connect_timeout)
            .finish()
    }
}

/// Falhas do transporte.
#[derive(Debug)]
#[non_exhaustive]
pub enum TransportError {
    /// A URL não usa `wss://`.
    InsecureUrl,
    /// URL ou cabeçalho inválido.
    InvalidRequest,
    /// TCP, TLS e upgrade não terminaram dentro do prazo.
    ConnectTimeout,
    /// Falha de rede, TLS ou WebSocket (inclui certificado recusado).
    WebSocket(tungstenite::Error),
    /// O servidor mandou uma mensagem de texto, que o protocolo não usa.
    UnexpectedMessage,
    /// Erro na camada de quadros.
    Frame(FrameError),
    /// Conexão encerrada sem quadro pendente.
    Closed,
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InsecureUrl => f.write_str("a URL precisa usar wss://"),
            Self::InvalidRequest => f.write_str("URL ou cabeçalho inválido"),
            Self::ConnectTimeout => f.write_str("prazo de conexão esgotado"),
            Self::WebSocket(err) => write!(f, "falha no WebSocket: {err}"),
            Self::UnexpectedMessage => f.write_str("mensagem WebSocket inesperada"),
            Self::Frame(err) => err.fmt(f),
            Self::Closed => f.write_str("conexão encerrada"),
        }
    }
}

impl std::error::Error for TransportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::WebSocket(err) => Some(err),
            Self::Frame(err) => Some(err),
            _ => None,
        }
    }
}

impl From<FrameError> for TransportError {
    fn from(err: FrameError) -> Self {
        Self::Frame(err)
    }
}

/// TLS com o provedor *ring*, escolhido pelo responsável do projeto.
#[expect(
    deprecated,
    reason = "o provedor ring foi a escolha registrada em docs/auditoria.md; ele não \
              oferece troca de chaves pós-quântica no TLS, risco aceito e documentado"
)]
fn tls_config(roots: Arc<RootCertStore>) -> Result<ClientConfig, TransportError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    Ok(ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| TransportError::InvalidRequest)?
        .with_root_certificates(roots)
        .with_no_client_auth())
}

/// Conexão que envia e recebe quadros. O primeiro quadro enviado leva o
/// cabeçalho de introdução.
pub struct FrameTransport {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    reader: FrameReader,
    pending: std::collections::VecDeque<Vec<u8>>,
    intro: Option<Vec<u8>>,
}

impl fmt::Debug for FrameTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FrameTransport")
            .field("pending", &self.pending.len())
            .finish()
    }
}

impl FrameTransport {
    /// Abre a conexão. `intro` é o cabeçalho enviado antes do primeiro quadro
    /// (por exemplo `WA 06 03`).
    pub async fn connect(config: &TransportConfig, intro: Vec<u8>) -> Result<Self, TransportError> {
        if !config.url.starts_with("wss://") {
            return Err(TransportError::InsecureUrl);
        }
        let mut request = config
            .url
            .as_str()
            .into_client_request()
            .map_err(|_| TransportError::InvalidRequest)?;
        let origin =
            HeaderValue::from_str(&config.origin).map_err(|_| TransportError::InvalidRequest)?;
        request.headers_mut().insert("Origin", origin);

        let mut ws_config = WebSocketConfig::default();
        // Uma mensagem traz no máximo um quadro inteiro do protocolo e seu prefixo.
        ws_config.max_message_size = Some(PROTOCOL_MAX_FRAME_LEN + 3);
        ws_config.max_frame_size = Some(PROTOCOL_MAX_FRAME_LEN + 3);
        let connector = Connector::Rustls(Arc::new(tls_config(config.roots.clone())?));

        let connecting = tokio_tungstenite::connect_async_tls_with_config(
            request,
            Some(ws_config),
            false,
            Some(connector),
        );
        let (ws, _) = tokio::time::timeout(config.connect_timeout, connecting)
            .await
            .map_err(|_| TransportError::ConnectTimeout)?
            .map_err(TransportError::WebSocket)?;
        Ok(Self {
            ws,
            reader: FrameReader::new(),
            pending: Default::default(),
            intro: Some(intro),
        })
    }

    /// Envia uma carga como um quadro.
    pub async fn send_frame(&mut self, payload: &[u8]) -> Result<(), TransportError> {
        let frame = encode_frame(payload, self.intro.as_deref())?;
        self.ws
            .send(Message::Binary(frame.into()))
            .await
            .map_err(TransportError::WebSocket)?;
        self.intro = None;
        Ok(())
    }

    /// Próximo quadro recebido. Ao fim do fluxo, falha com
    /// [`TransportError::Closed`] ou, se parou no meio de um quadro, com
    /// [`FrameError::UnexpectedEof`].
    pub async fn recv_frame(&mut self) -> Result<Vec<u8>, TransportError> {
        loop {
            if let Some(frame) = self.pending.pop_front() {
                return Ok(frame);
            }
            match self.ws.next().await {
                Some(Ok(Message::Binary(data))) => self.pending.extend(self.reader.push(&data)?),
                Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => {}
                Some(Ok(Message::Text(_))) => return Err(TransportError::UnexpectedMessage),
                Some(Ok(Message::Close(_))) | None => {
                    let reader = std::mem::take(&mut self.reader);
                    reader.finish()?;
                    return Err(TransportError::Closed);
                }
                Some(Err(err)) => return Err(TransportError::WebSocket(err)),
            }
        }
    }

    /// Fecha a conexão de forma ordenada.
    pub async fn close(mut self) -> Result<(), TransportError> {
        self.ws.close(None).await.map_err(TransportError::WebSocket)
    }
}
