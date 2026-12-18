//! Pareamento por código de 8 caracteres (whatsmeow `pair-code.go`): a chave
//! efêmera vai cifrada com uma chave derivada do código; o celular devolve a
//! dele do mesmo jeito; o companheiro envia o pacote de chaves cifrado e
//! deriva o segredo ADV.

use std::fmt;

use aes::Aes256;
use aes_gcm::Aes256Gcm;
use aes_gcm::aead::{Aead, KeyInit, Nonce};
use ctr::Ctr128BE;
use ctr::cipher::{KeyIvInit, StreamCipher};
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::KeyPair;

/// Alfabeto base32 do código (sem 0, I, O e U).
const ALPHABET: &[u8; 32] = b"123456789ABCDEFGHJKLMNPQRSTVWXYZ";
const PBKDF2_ROUNDS: u32 = 2 << 16;
/// Sal (32) + IV (16) + chave pública cifrada (32).
pub const WRAPPED_KEY_LEN: usize = 80;

/// Falhas do código de pareamento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PairCodeError {
    /// Número com até 6 dígitos.
    PhoneTooShort,
    /// Número começando com 0 (falta o código do país).
    PhoneNotInternational,
    /// Chave embrulhada do celular com tamanho errado.
    InvalidWrappedKey,
    /// A chave do celular, decifrada, não serve para DH.
    InvalidKey,
}

impl fmt::Display for PairCodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::PhoneTooShort => "número de telefone curto demais",
            Self::PhoneNotInternational => "número sem código do país",
            Self::InvalidWrappedKey => "chave do celular com tamanho inválido",
            Self::InvalidKey => "chave do celular inválida",
        })
    }
}

impl std::error::Error for PairCodeError {}

/// Só os dígitos do número, validado como no whatsmeow `PairPhone`.
pub fn normalize_phone(phone: &str) -> Result<String, PairCodeError> {
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    if digits.len() <= 6 {
        Err(PairCodeError::PhoneTooShort)
    } else if digits.starts_with('0') {
        Err(PairCodeError::PhoneNotInternational)
    } else {
        Ok(digits)
    }
}

/// Codifica 5 bytes em 8 caracteres do alfabeto do código.
fn encode_code(bytes: &[u8; 5]) -> String {
    let value = bytes.iter().fold(0u64, |acc, &b| (acc << 8) | u64::from(b));
    (0..8)
        .rev()
        .map(|i| char::from(ALPHABET[((value >> (i * 5)) & 31) as usize]))
        .collect()
}

fn code_cipher(code: &str, salt: &[u8], iv: &[u8; 16]) -> Ctr128BE<Aes256> {
    let key = Zeroizing::new(pbkdf2::pbkdf2_hmac_array::<Sha256, 32>(
        code.as_bytes(),
        salt,
        PBKDF2_ROUNDS,
    ));
    Ctr128BE::<Aes256>::new((&*key).into(), iv.into())
}

/// Início do pareamento por código.
pub struct CompanionHello {
    /// Código de 8 caracteres; mostre como `XXXX-XXXX`.
    pub code: String,
    /// Conteúdo de `link_code_pairing_wrapped_companion_ephemeral_pub`.
    pub wrapped_ephemeral: [u8; WRAPPED_KEY_LEN],
}

impl CompanionHello {
    /// Código formatado para o usuário digitar no celular.
    pub fn display_code(&self) -> String {
        format!("{}-{}", &self.code[..4], &self.code[4..])
    }
}

impl fmt::Debug for CompanionHello {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CompanionHello(..)")
    }
}

/// Gera o código e embrulha a chave efêmera. `salt`, `iv` e `code_bytes`
/// devem ser aleatórios e novos.
pub fn companion_hello(
    ephemeral: &KeyPair,
    salt: &[u8; 32],
    iv: &[u8; 16],
    code_bytes: &[u8; 5],
) -> CompanionHello {
    let code = encode_code(code_bytes);
    let mut public = *ephemeral.public();
    code_cipher(&code, salt, iv).apply_keystream(&mut public);
    let mut wrapped = [0; WRAPPED_KEY_LEN];
    wrapped[..32].copy_from_slice(salt);
    wrapped[32..48].copy_from_slice(iv);
    wrapped[48..].copy_from_slice(&public);
    CompanionHello {
        code,
        wrapped_ephemeral: wrapped,
    }
}

/// Aleatoriedade do passo final.
pub struct FinishRandom {
    pub adv_secret: [u8; 32],
    pub bundle_salt: [u8; 32],
    pub bundle_nonce: [u8; 12],
}

/// Resultado do passo final (`companion_finish`).
pub struct CompanionFinish {
    /// Conteúdo de `link_code_pairing_wrapped_key_bundle`.
    pub wrapped_key_bundle: Vec<u8>,
    /// Segredo ADV que valida o `pair-success` seguinte.
    pub adv_secret: Zeroizing<[u8; 32]>,
}

impl fmt::Debug for CompanionFinish {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CompanionFinish(..)")
    }
}

/// Processa a chave do celular e monta o pacote de chaves.
pub fn companion_finish(
    code: &str,
    ephemeral: &KeyPair,
    identity: &KeyPair,
    primary_wrapped_ephemeral: &[u8],
    primary_identity: &[u8; 32],
    random: &FinishRandom,
) -> Result<CompanionFinish, PairCodeError> {
    let wrapped: &[u8; WRAPPED_KEY_LEN] = primary_wrapped_ephemeral
        .get(..WRAPPED_KEY_LEN)
        .and_then(|w| w.try_into().ok())
        .ok_or(PairCodeError::InvalidWrappedKey)?;
    let iv: &[u8; 16] = wrapped[32..48]
        .try_into()
        .map_err(|_| PairCodeError::InvalidWrappedKey)?;
    let mut primary_ephemeral = [0; 32];
    primary_ephemeral.copy_from_slice(&wrapped[48..]);
    code_cipher(code, &wrapped[..32], iv).apply_keystream(&mut primary_ephemeral);

    let ephemeral_shared = ephemeral
        .dh(&primary_ephemeral)
        .ok_or(PairCodeError::InvalidKey)?;
    let mut bundle_key = Zeroizing::new([0; 32]);
    Hkdf::<Sha256>::new(Some(&random.bundle_salt), ephemeral_shared.as_ref())
        .expand(
            b"link_code_pairing_key_bundle_encryption_key",
            bundle_key.as_mut(),
        )
        .expect("32 bytes cabem no HKDF");
    let plaintext =
        Zeroizing::new([&identity.public()[..], primary_identity, &random.adv_secret].concat());
    let sealed = Aes256Gcm::new((&*bundle_key).into())
        .encrypt(
            &Nonce::<Aes256Gcm>::from(random.bundle_nonce),
            plaintext.as_slice(),
        )
        .map_err(|_| PairCodeError::InvalidKey)?;
    let wrapped_key_bundle = [&random.bundle_salt[..], &random.bundle_nonce, &sealed].concat();

    let identity_shared = identity
        .dh(primary_identity)
        .ok_or(PairCodeError::InvalidKey)?;
    let input = Zeroizing::new(
        [
            &ephemeral_shared[..],
            &identity_shared[..],
            &random.adv_secret,
        ]
        .concat(),
    );
    let mut adv_secret = Zeroizing::new([0; 32]);
    Hkdf::<Sha256>::new(None, &input)
        .expand(b"adv_secret", adv_secret.as_mut())
        .expect("32 bytes cabem no HKDF");
    Ok(CompanionFinish {
        wrapped_key_bundle,
        adv_secret,
    })
}
