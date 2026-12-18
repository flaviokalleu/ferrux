//! Ferrux: biblioteca não oficial do WhatsApp em Rust nativo.
//!
//! Estado atual: leitura local dos quadros binários de entrada e decodificação
//! do nó binário.
//! Não há conexão com o WhatsApp.
//!
//! ```
//! use ferrux::FrameReader;
//!
//! let mut reader = FrameReader::new();
//! let frames = reader.push(&[0, 0, 2, 0xAA, 0xBB])?;
//! assert_eq!(frames, vec![vec![0xAA, 0xBB]]);
//! reader.finish()?;
//! # Ok::<(), ferrux::FrameError>(())
//! ```

pub mod appstate;
pub mod auth;
mod binary;
mod cert;
pub mod device;
mod frame;
mod handshake;
pub mod history;
mod keys;
pub mod media;
pub mod message;
mod noise;
pub mod reconnect;
pub mod signal;
pub mod store;
mod transport;
mod xeddsa;

pub use binary::{
    AttrValue, BinaryError, Content, DICT_VERSION, EncodeError, Jid, MAX_NODE_DEPTH,
    MAX_UNPACKED_LEN, Node, decode_node, encode_node, unpack,
};

pub use cert::{CertError, WA_CERT_ROOT_KEY, verify_server_cert};
pub use handshake::{
    HANDSHAKE_RESPONSE_TIMEOUT, HandshakeError, HandshakeParams, WA_CONN_HEADER, perform_handshake,
};
pub use noise::{
    AwaitingClientFinish, AwaitingServerHello, ClientFinish, ClientHandshake, KeyPair,
    NOISE_XX_NAME, NoiseError, ServerHello, TAG_LEN, Transport,
};
pub use transport::{FrameTransport, TransportConfig, TransportError, WA_ORIGIN, WA_WEBSOCKET_URL};

pub use frame::{
    Decoded, FRAME_HEADER_LEN, FrameError, FrameReader, PROTOCOL_MAX_FRAME_LEN, decode_frame,
    encode_frame,
};
