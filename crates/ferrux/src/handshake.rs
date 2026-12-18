//! Handshake de conexão completo sobre o transporte: `ClientHello`,
//! `ServerHello` com certificado e `ClientFinish`, nas mensagens Protobuf
//! `HandshakeMessage` (whatsmeow `proto/waWa6`, `handshake.go` `doHandshake`).

use std::fmt;
use std::time::Duration;

use prost::Message;

use crate::cert::{CertError, verify_server_cert};
use crate::noise::{ClientHandshake, KeyPair, NoiseError, Transport};
use crate::transport::{FrameTransport, TransportError};

/// Cabeçalho de conexão: `WA`, versão mágica 6 e versão do dicionário
/// (whatsmeow `socket.WAConnHeader`, oxidezap `WA_CONN_HEADER`). É o prólogo do
/// Noise e a introdução do primeiro quadro quando não há roteamento.
pub const WA_CONN_HEADER: [u8; 4] = [b'W', b'A', 6, crate::binary::DICT_VERSION];

/// Prazo para o `ServerHello`, igual a whatsmeow `NoiseHandshakeResponseTimeout`.
pub const HANDSHAKE_RESPONSE_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, PartialEq, Message)]
struct HandshakeMessage {
    #[prost(message, optional, tag = "2")]
    client_hello: Option<ClientHello>,
    #[prost(message, optional, tag = "3")]
    server_hello: Option<ServerHello>,
    #[prost(message, optional, tag = "4")]
    client_finish: Option<ClientFinish>,
}

#[derive(Clone, PartialEq, Message)]
struct ClientHello {
    #[prost(bytes = "vec", optional, tag = "1")]
    ephemeral: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
struct ServerHello {
    #[prost(bytes = "vec", optional, tag = "1")]
    ephemeral: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "2")]
    r#static: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "3")]
    payload: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
struct ClientFinish {
    #[prost(bytes = "vec", optional, tag = "1")]
    r#static: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "2")]
    payload: Option<Vec<u8>>,
}

/// Parâmetros do handshake.
pub struct HandshakeParams<'a> {
    /// Cabeçalho de conexão já enviado como introdução (`WA 06 03`...).
    pub prologue: &'a [u8],
    /// Chave Noise estática do dispositivo.
    pub noise_key: KeyPair,
    /// Chave efêmera desta conexão (normalmente [`KeyPair::generate`]).
    pub ephemeral: KeyPair,
    /// `ClientPayload` serializado (login ou registro).
    pub client_payload: &'a [u8],
    /// Raiz do certificado; em produção [`crate::WA_CERT_ROOT_KEY`].
    pub cert_root: [u8; 32],
    /// Instante atual em segundos Unix, para a validade do certificado.
    pub now_unix: u64,
    pub response_timeout: Duration,
}

/// Falhas do handshake de conexão.
#[derive(Debug)]
#[non_exhaustive]
pub enum HandshakeError {
    Transport(TransportError),
    /// O servidor não respondeu dentro do prazo.
    Timeout,
    /// `HandshakeMessage` malformada ou sem as partes do `ServerHello`.
    MalformedServerHello,
    Noise(NoiseError),
    Cert(CertError),
}

impl fmt::Display for HandshakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport(err) => err.fmt(f),
            Self::Timeout => f.write_str("o servidor não respondeu ao handshake no prazo"),
            Self::MalformedServerHello => f.write_str("resposta do handshake malformada"),
            Self::Noise(err) => err.fmt(f),
            Self::Cert(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for HandshakeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Transport(err) => Some(err),
            Self::Noise(err) => Some(err),
            Self::Cert(err) => Some(err),
            Self::Timeout | Self::MalformedServerHello => None,
        }
    }
}

impl From<TransportError> for HandshakeError {
    fn from(err: TransportError) -> Self {
        Self::Transport(err)
    }
}

impl From<NoiseError> for HandshakeError {
    fn from(err: NoiseError) -> Self {
        Self::Noise(err)
    }
}

/// Executa o handshake e devolve as cifras de transporte. O conteúdo do
/// `ServerHello` só é usado depois de autenticado pelo Noise e pelo certificado.
pub async fn perform_handshake(
    transport: &mut FrameTransport,
    params: HandshakeParams<'_>,
) -> Result<Transport, HandshakeError> {
    let (hello, ephemeral) =
        ClientHandshake::start(params.prologue, params.noise_key, params.ephemeral, None);
    let client_hello = HandshakeMessage {
        client_hello: Some(ClientHello {
            ephemeral: Some(ephemeral),
        }),
        ..Default::default()
    };
    transport.send_frame(&client_hello.encode_to_vec()).await?;

    let response = tokio::time::timeout(params.response_timeout, transport.recv_frame())
        .await
        .map_err(|_| HandshakeError::Timeout)??;
    let server_hello = HandshakeMessage::decode(response.as_slice())
        .ok()
        .and_then(|m| m.server_hello)
        .ok_or(HandshakeError::MalformedServerHello)?;
    let (Some(server_ephemeral), Some(encrypted_static), Some(encrypted_payload)) = (
        server_hello.ephemeral,
        server_hello.r#static,
        server_hello.payload,
    ) else {
        return Err(HandshakeError::MalformedServerHello);
    };

    let (finish, server) =
        hello.read_server_hello(&server_ephemeral, &encrypted_static, &encrypted_payload)?;
    verify_server_cert(
        &server.payload,
        &server.server_static,
        &params.cert_root,
        params.now_unix,
    )
    .map_err(HandshakeError::Cert)?;

    let (client_finish, noise) = finish.write_client_finish(params.client_payload)?;
    let message = HandshakeMessage {
        client_finish: Some(ClientFinish {
            r#static: Some(client_finish.encrypted_static),
            payload: Some(client_finish.encrypted_payload),
        }),
        ..Default::default()
    };
    transport.send_frame(&message.encode_to_vec()).await?;
    Ok(noise)
}
