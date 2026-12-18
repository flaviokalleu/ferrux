//! Protocolo Signal no formato usado pelo WhatsApp: X3DH, Double Ratchet
//! (sessões 1:1) e Sender Keys (grupos).
//!
//! Constantes, rótulos de KDF e formatos conferidos em go.mau.fi/libsignal
//! v0.2.3 (whatsmeow) e no Zapo `src/signal`. Os testes usam vetores gerados
//! pela libsignal em Go (`tests/fixtures/libsignal_go_signal.tsv`).
//!
//! Tudo é sem E/S: o chamador guarda os estados e fornece chaves novas.
//! Toda operação trabalha numa cópia e só troca o estado se der certo, então
//! uma falha (MAC, assinatura, formato) não altera nada.

mod group;
mod message;
mod persist;
pub(crate) mod ratchet;
mod session;

use std::fmt;

pub use group::{SenderKeyDistribution, SenderKeyRecord};
pub use message::{PreKeySignalMessage, SignalMessage};
pub use session::{Decrypted, Encrypted, LocalIdentity, PreKeyBundle, Session};

/// Versão do protocolo: o byte de versão é `(3 << 4) | 3`.
pub const SIGNAL_VERSION: u8 = 3;
/// Mensagens futuras aceitas numa cadeia e chaves puladas guardadas
/// (libsignal `maxFutureMessages`, `maxMessageKeys`).
pub const MAX_FORWARD_JUMP: u32 = 2000;
/// Prefixo do tipo de chave Curve25519 nas chaves serializadas.
pub const DJB_TYPE: u8 = 0x05;

/// Falhas do Signal. Nenhuma altera o estado da sessão.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SignalError {
    /// Bytes que não formam a mensagem esperada.
    Malformed,
    /// Versão diferente da 3 (inclui tentativas de rebaixamento).
    UnsupportedVersion { version: u8 },
    /// Chave pública com tamanho ou tipo errado, ou de ordem baixa.
    InvalidKey,
    /// MAC da mensagem inválido.
    BadMac,
    /// Assinatura (prekey assinada ou Sender Key) inválida.
    BadSignature,
    /// Preenchimento ou cifra inválidos depois de um MAC válido.
    DecryptionFailed,
    /// Não há sessão (ou estado de grupo) para esta mensagem.
    NoSession,
    /// A prekey pedida pela mensagem não existe localmente.
    MissingPreKey,
    /// A identidade do remetente não é confiável para o chamador.
    UntrustedIdentity,
    /// Mensagem já recebida (contador antigo sem chave guardada).
    Duplicate,
    /// Contador além de [`MAX_FORWARD_JUMP`] mensagens à frente.
    TooFarAhead,
    /// O contador de 32 bits da cadeia acabou.
    CounterExhausted,
}

impl fmt::Display for SignalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed => f.write_str("mensagem Signal malformada"),
            Self::UnsupportedVersion { version } => {
                write!(f, "versão Signal {version} não suportada")
            }
            Self::InvalidKey => f.write_str("chave pública inválida"),
            Self::BadMac => f.write_str("MAC inválido"),
            Self::BadSignature => f.write_str("assinatura inválida"),
            Self::DecryptionFailed => f.write_str("falha ao decifrar"),
            Self::NoSession => f.write_str("sessão inexistente"),
            Self::MissingPreKey => f.write_str("prekey inexistente"),
            Self::UntrustedIdentity => f.write_str("identidade não confiável"),
            Self::Duplicate => f.write_str("mensagem duplicada"),
            Self::TooFarAhead => f.write_str("mensagem muito à frente na cadeia"),
            Self::CounterExhausted => f.write_str("contador da cadeia esgotado"),
        }
    }
}

impl std::error::Error for SignalError {}

/// Serializa uma chave pública com o prefixo de tipo.
pub fn serialize_public(key: &[u8; 32]) -> [u8; 33] {
    let mut out = [DJB_TYPE; 33];
    out[1..].copy_from_slice(key);
    out
}

/// Lê uma chave pública serializada (33 bytes, prefixo 0x05).
pub fn parse_public(bytes: &[u8]) -> Result<[u8; 32], SignalError> {
    match bytes {
        [DJB_TYPE, rest @ ..] => rest.try_into().map_err(|_| SignalError::InvalidKey),
        _ => Err(SignalError::InvalidKey),
    }
}

/// Assina a prekey: XEdDSA da chave pública serializada, como na libsignal
/// `GenerateSignedPreKey`.
pub fn sign_prekey(
    identity: &crate::KeyPair,
    prekey_public: &[u8; 32],
    random: &[u8; 64],
) -> [u8; 64] {
    identity.sign(&serialize_public(prekey_public), random)
}

/// Confere a assinatura de uma prekey assinada.
pub fn verify_prekey(
    identity_public: &[u8; 32],
    prekey_public: &[u8; 32],
    signature: &[u8; 64],
) -> bool {
    crate::xeddsa::verify(identity_public, &serialize_public(prekey_public), signature)
}
