//! Ferrux: biblioteca não oficial do WhatsApp em Rust nativo.
//!
//! Implementa localmente quadros, nó binário, Noise, Signal, pareamento,
//! mensagens 1:1 e de grupo, mídia, History Sync, App State Sync, estado
//! persistente e o laço da sessão. Nenhum fluxo foi validado contra o WhatsApp
//! real (veja `PROGRESS.md`).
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

#![forbid(unsafe_code)]

pub mod appstate;
pub mod auth;
mod binary;
mod cert;
pub mod client;
pub mod contacts;
pub mod device;
mod frame;
pub mod group;
mod handshake;
pub mod history;
pub mod iq;
mod keys;
pub mod lease;
pub mod media;
pub mod message;
pub mod newsletter;
mod noise;
pub mod presence;
pub mod profile;
pub mod reconnect;
pub mod signal;
pub mod status;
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
