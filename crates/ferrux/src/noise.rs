//! Handshake Noise XX do WhatsApp, lado cliente, e cifra de transporte.
//!
//! É `Noise_XX_25519_AESGCM_SHA256` da especificação Noise (rev. 34), com uma
//! diferença confirmada em whatsmeow `handshake.go` (`doHandshake`): a primeira
//! mensagem não leva carga útil e o hash da carga vazia não é misturado. Por isso
//! [`ClientHandshake::start`] recebe a carga como `Option`. O prólogo é o
//! cabeçalho de conexão (`WA 06 03`, mais o roteamento quando houver).
//!
//! As mensagens trafegam dentro do Protobuf `HandshakeMessage`; aqui ficam só
//! as partes criptográficas. A verificação do certificado do servidor é feita
//! pela camada acima, com a chave estática devolvida por [`AwaitingServerHello::read_server_hello`].

use std::fmt;

use aes_gcm::Aes256Gcm;
use aes_gcm::aead::{Aead, KeyInit, Payload};
use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub use crate::keys::KeyPair;

/// Nome do protocolo já completado com zeros até 32 bytes, como manda a
/// especificação e como o WhatsApp envia (whatsmeow `NoiseStartPattern`).
pub const NOISE_XX_NAME: &[u8; 32] = b"Noise_XX_25519_AESGCM_SHA256\0\0\0\0";

const KEY_LEN: usize = 32;

type Nonce = aes_gcm::aead::Nonce<Aes256Gcm>;
/// Tamanho da etiqueta de autenticação do AES-GCM.
pub const TAG_LEN: usize = 16;

/// Falhas do Noise. Todas são terminais para o handshake ou a conexão.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NoiseError {
    /// A etiqueta AES-GCM não confere: conteúdo adulterado ou chave errada.
    Authentication,
    /// Chave pública com tamanho diferente de 32 bytes.
    InvalidPublicKey { len: usize },
    /// Diffie-Hellman com resultado nulo (chave de ordem baixa).
    WeakPublicKey,
    /// Contador de nonce esgotado; a chave não pode mais ser usada.
    NonceExhausted,
}

impl fmt::Display for NoiseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Authentication => f.write_str("falha de autenticação AES-GCM"),
            Self::InvalidPublicKey { len } => {
                write!(f, "chave pública com {len} bytes, esperados 32")
            }
            Self::WeakPublicKey => f.write_str("chave pública de ordem baixa"),
            Self::NonceExhausted => f.write_str("contador de nonce esgotado"),
        }
    }
}

impl std::error::Error for NoiseError {}

fn public_key(bytes: &[u8]) -> Result<[u8; 32], NoiseError> {
    bytes
        .try_into()
        .map_err(|_| NoiseError::InvalidPublicKey { len: bytes.len() })
}

/// Nonce Noise para AES-GCM: 4 bytes zero e o contador em 8 bytes big-endian.
fn nonce(counter: u64) -> Nonce {
    let mut bytes = [0; 12];
    bytes[4..].copy_from_slice(&counter.to_be_bytes());
    Nonce::from(bytes)
}

/// HKDF da especificação Noise: duas saídas de 32 bytes, info vazia.
fn hkdf2(chaining_key: &[u8; 32], ikm: &[u8]) -> (Zeroizing<[u8; 32]>, Zeroizing<[u8; 32]>) {
    let mut okm = Zeroizing::new([0; 2 * KEY_LEN]);
    Hkdf::<Sha256>::new(Some(chaining_key), ikm)
        .expand(&[], okm.as_mut())
        .expect("64 bytes estão abaixo do limite de 255 * 32 do HKDF-SHA256");
    let mut first = Zeroizing::new([0; KEY_LEN]);
    let mut second = Zeroizing::new([0; KEY_LEN]);
    first.copy_from_slice(&okm[..KEY_LEN]);
    second.copy_from_slice(&okm[KEY_LEN..]);
    (first, second)
}

/// Chave AES-256-GCM e contador de nonce (CipherState do Noise).
struct CipherState {
    cipher: Aes256Gcm,
    counter: u64,
}

impl CipherState {
    fn new(key: &[u8; 32]) -> Self {
        Self {
            cipher: Aes256Gcm::new(key.into()),
            counter: 0,
        }
    }

    /// Reserva o próximo nonce. `u64::MAX` é reservado pela especificação.
    fn next_nonce(&self) -> Result<Nonce, NoiseError> {
        if self.counter == u64::MAX {
            return Err(NoiseError::NonceExhausted);
        }
        Ok(nonce(self.counter))
    }

    fn seal(&mut self, ad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, NoiseError> {
        let nonce = self.next_nonce()?;
        let ciphertext = self
            .cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: plaintext,
                    aad: ad,
                },
            )
            .map_err(|_| NoiseError::Authentication)?;
        self.counter += 1;
        Ok(ciphertext)
    }

    /// Só avança o contador se a etiqueta conferir.
    fn open(&mut self, ad: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, NoiseError> {
        let nonce = self.next_nonce()?;
        let plaintext = self
            .cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: ciphertext,
                    aad: ad,
                },
            )
            .map_err(|_| NoiseError::Authentication)?;
        self.counter += 1;
        Ok(plaintext)
    }
}

/// SymmetricState do Noise: hash da transcrição, chave de encadeamento e cifra.
struct SymmetricState {
    h: [u8; 32],
    ck: Zeroizing<[u8; 32]>,
    cipher: Option<CipherState>,
}

impl SymmetricState {
    fn new(prologue: &[u8]) -> Self {
        let mut state = Self {
            h: *NOISE_XX_NAME,
            ck: Zeroizing::new(*NOISE_XX_NAME),
            cipher: None,
        };
        state.mix_hash(prologue);
        state
    }

    fn mix_hash(&mut self, data: &[u8]) {
        self.h = Sha256::new()
            .chain_update(self.h)
            .chain_update(data)
            .finalize()
            .into();
    }

    fn mix_key(&mut self, ikm: &[u8]) {
        let (ck, key) = hkdf2(&self.ck, ikm);
        self.ck = ck;
        self.cipher = Some(CipherState::new(&key));
    }

    fn encrypt_and_hash(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, NoiseError> {
        let ciphertext = match &mut self.cipher {
            Some(cipher) => cipher.seal(&self.h, plaintext)?,
            None => plaintext.to_vec(),
        };
        self.mix_hash(&ciphertext);
        Ok(ciphertext)
    }

    fn decrypt_and_hash(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, NoiseError> {
        let plaintext = match &mut self.cipher {
            Some(cipher) => cipher.open(&self.h, ciphertext)?,
            None => ciphertext.to_vec(),
        };
        self.mix_hash(ciphertext);
        Ok(plaintext)
    }

    fn split(self) -> Transport {
        let (send, recv) = hkdf2(&self.ck, &[]);
        Transport {
            send: CipherState::new(&send),
            recv: CipherState::new(&recv),
            handshake_hash: self.h,
        }
    }
}

/// Início do handshake do cliente.
pub struct ClientHandshake;

impl ClientHandshake {
    /// Mistura o prólogo e a chave efêmera e devolve o estado seguinte e os
    /// bytes da primeira mensagem: a chave efêmera pública seguida da carga.
    /// No WhatsApp a carga é `None` e a mensagem é só a efêmera (`ClientHello`).
    pub fn start(
        prologue: &[u8],
        static_key: KeyPair,
        ephemeral: KeyPair,
        payload: Option<&[u8]>,
    ) -> (AwaitingServerHello, Vec<u8>) {
        let mut symmetric = SymmetricState::new(prologue);
        symmetric.mix_hash(ephemeral.public());
        let mut message = ephemeral.public().to_vec();
        if let Some(payload) = payload {
            symmetric.mix_hash(payload);
            message.extend_from_slice(payload);
        }
        (
            AwaitingServerHello {
                symmetric,
                static_key,
                ephemeral,
            },
            message,
        )
    }
}

/// Aguardando o `ServerHello`.
pub struct AwaitingServerHello {
    symmetric: SymmetricState,
    static_key: KeyPair,
    ephemeral: KeyPair,
}

/// Resultado autenticado do `ServerHello`.
pub struct ServerHello {
    /// Chave estática do servidor, a ser conferida com o certificado.
    pub server_static: [u8; 32],
    /// Carga decifrada (no WhatsApp, o certificado Noise).
    pub payload: Vec<u8>,
}

impl fmt::Debug for ServerHello {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerHello")
            .field("payload_len", &self.payload.len())
            .finish()
    }
}

impl AwaitingServerHello {
    /// Processa `e, ee, s, es` e a carga. Consome o estado: se a autenticação
    /// falhar, nenhum estado parcial sobra para ser reutilizado.
    pub fn read_server_hello(
        mut self,
        server_ephemeral: &[u8],
        encrypted_static: &[u8],
        encrypted_payload: &[u8],
    ) -> Result<(AwaitingClientFinish, ServerHello), NoiseError> {
        let server_ephemeral = public_key(server_ephemeral)?;
        let s = &mut self.symmetric;
        s.mix_hash(&server_ephemeral);
        s.mix_key(
            self.ephemeral
                .dh(&server_ephemeral)
                .ok_or(NoiseError::WeakPublicKey)?
                .as_ref(),
        );
        let server_static = public_key(&Zeroizing::new(s.decrypt_and_hash(encrypted_static)?))?;
        s.mix_key(
            self.ephemeral
                .dh(&server_static)
                .ok_or(NoiseError::WeakPublicKey)?
                .as_ref(),
        );
        let payload = s.decrypt_and_hash(encrypted_payload)?;
        let next = AwaitingClientFinish {
            symmetric: self.symmetric,
            static_key: self.static_key,
            server_ephemeral,
        };
        Ok((
            next,
            ServerHello {
                server_static,
                payload,
            },
        ))
    }
}

/// Aguardando o envio do `ClientFinish`.
pub struct AwaitingClientFinish {
    symmetric: SymmetricState,
    static_key: KeyPair,
    server_ephemeral: [u8; 32],
}

/// Partes cifradas do `ClientFinish`.
pub struct ClientFinish {
    pub encrypted_static: Vec<u8>,
    pub encrypted_payload: Vec<u8>,
}

impl fmt::Debug for ClientFinish {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientFinish")
            .field("encrypted_static_len", &self.encrypted_static.len())
            .field("encrypted_payload_len", &self.encrypted_payload.len())
            .finish()
    }
}

impl AwaitingClientFinish {
    /// Processa `s, se` e a carga (no WhatsApp, o `ClientPayload`) e deriva as
    /// chaves de transporte.
    pub fn write_client_finish(
        mut self,
        payload: &[u8],
    ) -> Result<(ClientFinish, Transport), NoiseError> {
        let s = &mut self.symmetric;
        let encrypted_static = s.encrypt_and_hash(self.static_key.public())?;
        s.mix_key(
            self.static_key
                .dh(&self.server_ephemeral)
                .ok_or(NoiseError::WeakPublicKey)?
                .as_ref(),
        );
        let encrypted_payload = s.encrypt_and_hash(payload)?;
        Ok((
            ClientFinish {
                encrypted_static,
                encrypted_payload,
            },
            self.symmetric.split(),
        ))
    }
}

/// Cifras de transporte após o handshake: uma por direção, sem dado associado.
pub struct Transport {
    send: CipherState,
    recv: CipherState,
    handshake_hash: [u8; 32],
}

impl Transport {
    pub fn encrypt(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, NoiseError> {
        self.send.seal(&[], plaintext)
    }

    /// Falha sem avançar o contador se o quadro foi adulterado.
    pub fn decrypt(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, NoiseError> {
        self.recv.open(&[], ciphertext)
    }

    /// Hash final da transcrição (para vinculação de canal e testes).
    pub fn handshake_hash(&self) -> &[u8; 32] {
        &self.handshake_hash
    }
}

impl fmt::Debug for Transport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Transport")
            .field("sent", &self.send.counter)
            .field("received", &self.recv.counter)
            .finish()
    }
}
