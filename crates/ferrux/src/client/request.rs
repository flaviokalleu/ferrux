//! Envio pela sessão aberta: o nó é montado com o `Device` (que o laço
//! empresta) e a resposta de mesmo `id` (`iq` ou `ack`) volta a quem pediu
//! (whatsmeow `request.go` `sendIQ`/`waitResponse`, `send.go` `SendMessage`).

use std::time::Duration;

use tokio::sync::oneshot;

use crate::Node;
use crate::device::{Device, DeviceError};
use crate::store::StateStore;

/// Prazo da resposta (whatsmeow `defaultRequestTimeout`).
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(75);

/// Monta o nó a enviar; pode cifrar e gravar no `Device`.
pub type BuildNode<D> = Box<dyn FnOnce(&mut Device<D>) -> Result<Node, DeviceError> + Send>;

pub struct Request<D: StateStore> {
    pub(super) build: BuildNode<D>,
    pub(super) reply: oneshot::Sender<Result<Node, RequestError>>,
}

/// Pedido e onde esperar a resposta. A resposta é o nó cru: `iq type="error"`
/// ou `ack` com `error` chegam como `Ok`, para quem pediu interpretar.
/// Se a sessão terminar antes, o receptor recebe erro de canal fechado.
pub fn request<D: StateStore>(
    build: impl FnOnce(&mut Device<D>) -> Result<Node, DeviceError> + Send + 'static,
) -> (Request<D>, oneshot::Receiver<Result<Node, RequestError>>) {
    let (reply, receiver) = oneshot::channel();
    (
        Request {
            build: Box::new(build),
            reply,
        },
        receiver,
    )
}

#[derive(Debug)]
#[non_exhaustive]
pub enum RequestError {
    /// A montagem falhou; o estado não mudou.
    Device(DeviceError),
    /// O nó montado não tem `id` texto para casar a resposta.
    NoId,
    /// Já há pedidos demais esperando resposta.
    TooMany,
    /// Sem resposta dentro de [`REQUEST_TIMEOUT`].
    Timeout,
}

impl std::fmt::Display for RequestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Device(err) => write!(f, "falha ao montar o pedido: {err}"),
            Self::NoId => f.write_str("pedido sem id"),
            Self::TooMany => f.write_str("pedidos demais aguardando resposta"),
            Self::Timeout => f.write_str("sem resposta no prazo"),
        }
    }
}

impl std::error::Error for RequestError {}
