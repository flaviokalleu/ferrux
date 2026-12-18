//! Certificado Noise do servidor (carga do `ServerHello`).
//!
//! Regras confirmadas em whatsmeow `handshake.go` (`verifyServerCert`,
//! `checkCertValidity`), oxidezap `wacore/noise/src/handshake.rs` e Zapo
//! `src/transport/noise/WaNoiseCert.ts`: a raiz assina o intermediário, o
//! intermediário (serial do emissor 0) assina a folha, a folha certifica a
//! chave estática do Noise e as duas datas de validade são conferidas.

use std::fmt;

use prost::Message;

use crate::xeddsa;

/// Chave raiz do WhatsApp ("WhatsAppLongTerm1"); igual em whatsmeow,
/// oxidezap, Baileys e Zapo nos SHAs auditados.
pub const WA_CERT_ROOT_KEY: [u8; 32] = [
    0x14, 0x23, 0x75, 0x57, 0x4d, 0x0a, 0x58, 0x71, 0x66, 0xaa, 0xe7, 0x1e, 0xbe, 0x51, 0x64, 0x37,
    0xc4, 0xa2, 0x8b, 0x73, 0xe3, 0x69, 0x5c, 0x6c, 0xe1, 0xf7, 0xf9, 0x54, 0x5d, 0xa8, 0xee, 0x6b,
];

/// Serial que a raiz atribui como emissora do intermediário.
const ROOT_SERIAL: u32 = 0;

#[derive(Clone, PartialEq, Message)]
struct CertChain {
    #[prost(message, optional, tag = "1")]
    leaf: Option<NoiseCertificate>,
    #[prost(message, optional, tag = "2")]
    intermediate: Option<NoiseCertificate>,
}

#[derive(Clone, PartialEq, Message)]
struct NoiseCertificate {
    #[prost(bytes = "vec", optional, tag = "1")]
    details: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "2")]
    signature: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
struct Details {
    #[prost(uint32, optional, tag = "1")]
    serial: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    issuer_serial: Option<u32>,
    #[prost(bytes = "vec", optional, tag = "3")]
    key: Option<Vec<u8>>,
    #[prost(uint64, optional, tag = "4")]
    not_before: Option<u64>,
    #[prost(uint64, optional, tag = "5")]
    not_after: Option<u64>,
}

/// Por que o certificado do servidor foi recusado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CertError {
    /// Protobuf malformado.
    Malformed,
    /// Falta um campo obrigatório ou ele tem tamanho errado.
    MissingField,
    /// Assinatura XEdDSA inválida.
    BadSignature,
    /// Serial do emissor diferente do esperado.
    WrongIssuer,
    /// A chave da folha não é a chave estática do handshake.
    KeyMismatch,
    /// Fora do período de validade.
    Expired,
}

impl fmt::Display for CertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Malformed => "certificado do servidor malformado",
            Self::MissingField => "certificado do servidor incompleto",
            Self::BadSignature => "assinatura do certificado do servidor inválida",
            Self::WrongIssuer => "emissor do certificado do servidor inesperado",
            Self::KeyMismatch => "certificado não corresponde à chave estática do servidor",
            Self::Expired => "certificado do servidor fora da validade",
        })
    }
}

impl std::error::Error for CertError {}

/// Confere a cadeia `cert_chain` com a raiz `root_key`, a chave estática do
/// handshake e o instante `now_unix` (segundos). Em produção, `root_key` é
/// [`WA_CERT_ROOT_KEY`]; o parâmetro existe para testes com raiz sintética.
pub fn verify_server_cert(
    cert_chain: &[u8],
    server_static: &[u8; 32],
    root_key: &[u8; 32],
    now_unix: u64,
) -> Result<(), CertError> {
    let chain = CertChain::decode(cert_chain).map_err(|_| CertError::Malformed)?;
    let intermediate = verified_details(chain.intermediate, root_key)?;
    // Campo ausente vale 0, como `GetIssuerSerial()` no whatsmeow.
    if intermediate.issuer_serial.unwrap_or(0) != ROOT_SERIAL {
        return Err(CertError::WrongIssuer);
    }
    let intermediate_key = key(&intermediate)?;
    check_validity(&intermediate, now_unix)?;

    let leaf = verified_details(chain.leaf, &intermediate_key)?;
    if leaf.issuer_serial.unwrap_or(0) != intermediate.serial.unwrap_or(0) {
        return Err(CertError::WrongIssuer);
    }
    if key(&leaf)? != *server_static {
        return Err(CertError::KeyMismatch);
    }
    check_validity(&leaf, now_unix)
}

/// Confere a assinatura antes de interpretar os detalhes.
fn verified_details(
    cert: Option<NoiseCertificate>,
    signer: &[u8; 32],
) -> Result<Details, CertError> {
    let cert = cert.ok_or(CertError::MissingField)?;
    let details = cert.details.ok_or(CertError::MissingField)?;
    let signature: [u8; 64] = cert
        .signature
        .as_deref()
        .and_then(|s| s.try_into().ok())
        .ok_or(CertError::MissingField)?;
    if !xeddsa::verify(signer, &details, &signature) {
        return Err(CertError::BadSignature);
    }
    Details::decode(details.as_slice()).map_err(|_| CertError::Malformed)
}

fn key(details: &Details) -> Result<[u8; 32], CertError> {
    details
        .key
        .as_deref()
        .and_then(|k| k.try_into().ok())
        .ok_or(CertError::MissingField)
}

/// Sem datas o whatsmeow trataria como expirado (Unix 0); aqui a ausência é erro.
fn check_validity(details: &Details, now_unix: u64) -> Result<(), CertError> {
    let (Some(not_before), Some(not_after)) = (details.not_before, details.not_after) else {
        return Err(CertError::MissingField);
    };
    if now_unix < not_before || now_unix > not_after {
        return Err(CertError::Expired);
    }
    Ok(())
}
