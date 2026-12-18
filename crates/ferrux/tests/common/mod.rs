//! Servidor `wss://` local para os testes, com certificado autoassinado.
#![allow(dead_code, reason = "cada teste usa uma parte dos auxiliares")]

use std::sync::Arc;

use ferrux::TransportConfig;
use rustls::RootCertStore;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

pub struct Server {
    pub url: String,
    pub roots: Arc<RootCertStore>,
    pub acceptor: TlsAcceptor,
    pub listener: TcpListener,
}

/// Servidor TLS local para `names`; o cliente confia no certificado gerado.
pub async fn server(names: &[&str]) -> Server {
    let cert =
        rcgen::generate_simple_self_signed(names.iter().map(|n| n.to_string()).collect::<Vec<_>>())
            .unwrap();
    let cert_der = CertificateDer::from(cert.cert.der().to_vec());
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der()));
    #[allow(deprecated, reason = "mesmo provedor ring do cliente, só no teste")]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert_der.clone()], key)
        .unwrap();
    let mut roots = RootCertStore::empty();
    roots.add(cert_der).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    Server {
        url: format!("wss://localhost:{port}/ws/chat"),
        roots: Arc::new(roots),
        acceptor: TlsAcceptor::from(Arc::new(config)),
        listener,
    }
}

pub fn config(server: &Server) -> TransportConfig {
    TransportConfig {
        url: server.url.clone(),
        roots: server.roots.clone(),
        ..TransportConfig::default()
    }
}

pub type ServerWs =
    tokio_tungstenite::WebSocketStream<tokio_rustls::server::TlsStream<tokio::net::TcpStream>>;

/// Aceita uma conexão e devolve o WebSocket do servidor e o `Origin` recebido.
pub async fn accept(server: &Server) -> (ServerWs, Option<String>) {
    let (tcp, _) = server.listener.accept().await.unwrap();
    let tls = server.acceptor.accept(tcp).await.unwrap();
    let mut origin = None;
    let ws = tokio_tungstenite::accept_hdr_async(tls, |req: &Request, resp: Response| {
        origin = req
            .headers()
            .get("Origin")
            .map(|v| v.to_str().unwrap().to_owned());
        Ok(resp)
    })
    .await
    .unwrap();
    (ws, origin)
}
