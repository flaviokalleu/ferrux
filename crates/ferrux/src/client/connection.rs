//! Conexão autenticada: quadros WebSocket cifrados com as chaves Noise do
//! handshake, cada um com um nó binário (whatsmeow `NoiseSocket`,
//! `binary.Marshal` com o byte de flags 0 e `Unpack` na leitura).

use crate::noise::{NoiseError, Transport};
use crate::{
    BinaryError, EncodeError, FrameTransport, Node, TransportError, decode_node, encode_node,
    unpack,
};

/// Byte de flags de um nó enviado sem compressão.
const UNCOMPRESSED: u8 = 0;

#[derive(Debug)]
#[non_exhaustive]
pub enum ConnectionError {
    Transport(TransportError),
    Noise(NoiseError),
    Binary(BinaryError),
    Encode(EncodeError),
}

impl std::fmt::Display for ConnectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transport(err) => write!(f, "transporte: {err}"),
            Self::Noise(err) => write!(f, "Noise: {err}"),
            Self::Binary(err) => write!(f, "nó recebido inválido: {err}"),
            Self::Encode(err) => write!(f, "nó a enviar inválido: {err}"),
        }
    }
}

impl std::error::Error for ConnectionError {}

/// Canal de nós de uma sessão. A `Connection` é a implementação real; os
/// testes usam um par em memória para exercitar o laço sem servidor.
pub trait NodeStream {
    fn send_node(&mut self, node: &Node) -> impl Future<Output = Result<(), ConnectionError>>;
    fn recv_node(&mut self) -> impl Future<Output = Result<Node, ConnectionError>>;
}

pub struct Connection {
    frames: FrameTransport,
    noise: Transport,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Connection(..)")
    }
}

impl Connection {
    /// Usa o transporte e as chaves devolvidas por `perform_handshake`.
    pub fn new(frames: FrameTransport, noise: Transport) -> Self {
        Self { frames, noise }
    }

    pub async fn close(self) -> Result<(), ConnectionError> {
        self.frames
            .close()
            .await
            .map_err(ConnectionError::Transport)
    }
}

impl NodeStream for Connection {
    async fn send_node(&mut self, node: &Node) -> Result<(), ConnectionError> {
        let mut payload = vec![UNCOMPRESSED];
        payload.extend(encode_node(node).map_err(ConnectionError::Encode)?);
        let ciphertext = self
            .noise
            .encrypt(&payload)
            .map_err(ConnectionError::Noise)?;
        self.frames
            .send_frame(&ciphertext)
            .await
            .map_err(ConnectionError::Transport)
    }

    async fn recv_node(&mut self) -> Result<Node, ConnectionError> {
        let frame = self
            .frames
            .recv_frame()
            .await
            .map_err(ConnectionError::Transport)?;
        let plaintext = self.noise.decrypt(&frame).map_err(ConnectionError::Noise)?;
        let unpacked = unpack(&plaintext).map_err(ConnectionError::Binary)?;
        decode_node(&unpacked).map_err(ConnectionError::Binary)
    }
}
