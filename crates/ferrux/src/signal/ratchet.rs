//! Derivações do Signal: X3DH, cadeia raiz, cadeias de mensagens e cifra
//! AES-256-CBC. Rótulos da libsignal: `WhisperText`, `WhisperRatchet`,
//! `WhisperMessageKeys` e `WhisperGroup`.

use aes::Aes256;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use zeroize::{Zeroize, Zeroizing};

use super::SignalError;
use crate::KeyPair;

type HmacSha256 = Hmac<Sha256>;

const MESSAGE_KEY_SEED: u8 = 0x01;
const CHAIN_KEY_SEED: u8 = 0x02;

pub(crate) fn hkdf<const N: usize>(
    salt: Option<&[u8]>,
    ikm: &[u8],
    info: &[u8],
) -> Zeroizing<[u8; N]> {
    let mut out = Zeroizing::new([0; N]);
    Hkdf::<Sha256>::new(salt, ikm)
        .expand(info, out.as_mut())
        .expect("N cabe no limite do HKDF");
    out
}

pub(crate) fn hmac(key: &[u8], data: &[&[u8]]) -> HmacSha256 {
    let mut mac = <HmacSha256 as KeyInit>::new_from_slice(key).expect("HMAC aceita qualquer chave");
    for part in data {
        mac.update(part);
    }
    mac
}

pub(super) fn dh(ours: &KeyPair, theirs: &[u8; 32]) -> Result<Zeroizing<[u8; 32]>, SignalError> {
    ours.dh(theirs).ok_or(SignalError::InvalidKey)
}

/// Divide 64 bytes em (chave raiz, chave de cadeia).
fn split64(okm: &[u8; 64]) -> ([u8; 32], ChainKey) {
    let mut root = [0; 32];
    let mut chain = [0; 32];
    root.copy_from_slice(&okm[..32]);
    chain.copy_from_slice(&okm[32..]);
    (
        root,
        ChainKey {
            key: chain,
            index: 0,
        },
    )
}

/// X3DH: segredos DH concatenados após 32 bytes 0xFF, HKDF `WhisperText`.
pub(super) fn derive_initial(secrets: &[&[u8; 32]]) -> ([u8; 32], ChainKey) {
    let mut ikm = Zeroizing::new(vec![0xFF; 32]);
    for secret in secrets {
        ikm.extend_from_slice(secret.as_slice());
    }
    split64(&hkdf::<64>(None, &ikm, b"WhisperText"))
}

/// Passo da cadeia raiz: DH(nossa catraca, catraca deles), HKDF `WhisperRatchet`.
pub(super) fn ratchet_root(
    root: &[u8; 32],
    ours: &KeyPair,
    theirs: &[u8; 32],
) -> Result<([u8; 32], ChainKey), SignalError> {
    let shared = dh(ours, theirs)?;
    Ok(split64(&hkdf::<64>(
        Some(root),
        shared.as_ref(),
        b"WhisperRatchet",
    )))
}

/// Chave de cadeia simétrica (1:1 e grupos usam o mesmo HMAC).
#[derive(Clone)]
pub(super) struct ChainKey {
    pub key: [u8; 32],
    pub index: u32,
}

impl ChainKey {
    pub fn message_seed(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(
            hmac(&self.key, &[&[MESSAGE_KEY_SEED]])
                .finalize()
                .into_bytes()
                .into(),
        )
    }

    pub fn next(&self) -> Result<Self, SignalError> {
        Ok(Self {
            key: hmac(&self.key, &[&[CHAIN_KEY_SEED]])
                .finalize()
                .into_bytes()
                .into(),
            index: self
                .index
                .checked_add(1)
                .ok_or(SignalError::CounterExhausted)?,
        })
    }

    pub fn message_keys(&self) -> MessageKeys {
        MessageKeys::from_seed(&self.message_seed(), self.index)
    }
}

impl Drop for ChainKey {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

/// Chaves de uma mensagem 1:1 (`WhisperMessageKeys`: cifra, MAC e IV).
#[derive(Clone)]
pub(super) struct MessageKeys {
    pub cipher: [u8; 32],
    pub mac: [u8; 32],
    pub iv: [u8; 16],
    pub index: u32,
}

impl MessageKeys {
    fn from_seed(seed: &[u8; 32], index: u32) -> Self {
        let okm = hkdf::<80>(None, seed, b"WhisperMessageKeys");
        let mut keys = Self {
            cipher: [0; 32],
            mac: [0; 32],
            iv: [0; 16],
            index,
        };
        keys.cipher.copy_from_slice(&okm[..32]);
        keys.mac.copy_from_slice(&okm[32..64]);
        keys.iv.copy_from_slice(&okm[64..]);
        keys
    }
}

impl Drop for MessageKeys {
    fn drop(&mut self) {
        self.cipher.zeroize();
        self.mac.zeroize();
        self.iv.zeroize();
    }
}

/// Chaves de uma mensagem de grupo (`WhisperGroup`: IV e cifra).
pub(super) fn group_message_keys(seed: &[u8; 32]) -> (Zeroizing<[u8; 16]>, Zeroizing<[u8; 32]>) {
    let okm = hkdf::<48>(None, seed, b"WhisperGroup");
    let mut iv = Zeroizing::new([0; 16]);
    let mut key = Zeroizing::new([0; 32]);
    iv.copy_from_slice(&okm[..16]);
    key.copy_from_slice(&okm[16..]);
    (iv, key)
}

pub(crate) fn cbc_encrypt(key: &[u8; 32], iv: &[u8; 16], plaintext: &[u8]) -> Vec<u8> {
    cbc::Encryptor::<Aes256>::new(key.into(), iv.into()).encrypt_padded_vec::<Pkcs7>(plaintext)
}

pub(crate) fn cbc_decrypt(
    key: &[u8; 32],
    iv: &[u8; 16],
    ciphertext: &[u8],
) -> Result<Vec<u8>, SignalError> {
    cbc::Decryptor::<Aes256>::new(key.into(), iv.into())
        .decrypt_padded_vec::<Pkcs7>(ciphertext)
        .map_err(|_| SignalError::DecryptionFailed)
}
