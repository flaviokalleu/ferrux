//! AES-256-CBC + HMAC-SHA256 truncado (10 bytes) com chaves derivadas por
//! HKDF da `mediaKey` e do tipo de mídia.

use hmac::Mac;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::signal::ratchet::{cbc_decrypt, cbc_encrypt, hkdf, hmac};

const MAC_LEN: usize = 10;
const EXPANDED_LEN: usize = 112;

/// Tipo de mídia; define o rótulo da derivação de chaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    /// Imagens e figurinhas.
    Image,
    /// Vídeos e GIFs.
    Video,
    /// Áudios e voz (PTT).
    Audio,
    /// Documentos e PDFs.
    Document,
    History,
    AppState,
    StickerPack,
    LinkThumbnail,
}

impl MediaKind {
    fn info(self) -> &'static [u8] {
        match self {
            Self::Image => b"WhatsApp Image Keys",
            Self::Video => b"WhatsApp Video Keys",
            Self::Audio => b"WhatsApp Audio Keys",
            Self::Document => b"WhatsApp Document Keys",
            Self::History => b"WhatsApp History Keys",
            Self::AppState => b"WhatsApp App State Keys",
            Self::StickerPack => b"WhatsApp Sticker Pack Keys",
            Self::LinkThumbnail => b"WhatsApp Link Thumbnail Keys",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MediaError {
    TooLarge,
    TooShort,
    /// SHA-256 do arquivo cifrado difere do anunciado.
    EncryptedHashMismatch,
    BadMac,
    DecryptionFailed,
    /// SHA-256 do arquivo decifrado difere do anunciado.
    HashMismatch,
}

impl std::fmt::Display for MediaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "mídia acima do limite",
            Self::TooShort => "mídia curta demais",
            Self::EncryptedHashMismatch => "SHA-256 da mídia cifrada não confere",
            Self::BadMac => "MAC da mídia inválido",
            Self::DecryptionFailed => "falha ao decifrar a mídia",
            Self::HashMismatch => "SHA-256 da mídia não confere",
        })
    }
}

impl std::error::Error for MediaError {}

struct Keys {
    iv: [u8; 16],
    cipher: Zeroizing<[u8; 32]>,
    mac: Zeroizing<[u8; 32]>,
}

fn keys(media_key: &[u8; 32], kind: MediaKind) -> Keys {
    let expanded = hkdf::<EXPANDED_LEN>(None, media_key, kind.info());
    let mut cipher = Zeroizing::new([0; 32]);
    let mut mac = Zeroizing::new([0; 32]);
    cipher.copy_from_slice(&expanded[16..48]);
    mac.copy_from_slice(&expanded[48..80]);
    Keys {
        iv: expanded[..16].try_into().expect("16 bytes"),
        cipher,
        mac,
    }
}

/// Resultado da cifra, com os campos que vão na mensagem de mídia.
#[derive(Clone, PartialEq, Eq)]
pub struct EncryptedMedia {
    /// Bytes a enviar: cifra ‖ MAC de 10 bytes.
    pub data: Vec<u8>,
    pub file_sha256: [u8; 32],
    pub file_enc_sha256: [u8; 32],
    pub file_length: u64,
}

impl std::fmt::Debug for EncryptedMedia {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EncryptedMedia")
            .field("file_length", &self.file_length)
            .finish_non_exhaustive()
    }
}

/// Cifra um arquivo. `media_key` deve ser aleatória e nova a cada arquivo.
pub fn encrypt_media(plaintext: &[u8], media_key: &[u8; 32], kind: MediaKind) -> EncryptedMedia {
    let k = keys(media_key, kind);
    let mut data = cbc_encrypt(&k.cipher, &k.iv, plaintext);
    let mac = hmac(&*k.mac, &[&k.iv, &data]).finalize().into_bytes();
    data.extend_from_slice(&mac[..MAC_LEN]);
    EncryptedMedia {
        file_enc_sha256: Sha256::digest(&data).into(),
        file_sha256: Sha256::digest(plaintext).into(),
        file_length: plaintext.len() as u64,
        data,
    }
}

/// Confere e decifra um arquivo baixado: SHA-256 cifrado, MAC, cifra e
/// SHA-256 do resultado, nessa ordem. `max_len` limita o tamanho aceito.
pub fn decrypt_media(
    data: &[u8],
    media_key: &[u8; 32],
    kind: MediaKind,
    file_enc_sha256: &[u8; 32],
    file_sha256: &[u8; 32],
    max_len: usize,
) -> Result<Vec<u8>, MediaError> {
    if data.len() > max_len {
        return Err(MediaError::TooLarge);
    }
    if data.len() <= MAC_LEN {
        return Err(MediaError::TooShort);
    }
    if Sha256::digest(data).as_slice() != file_enc_sha256 {
        return Err(MediaError::EncryptedHashMismatch);
    }
    let (ciphertext, mac) = data.split_at(data.len() - MAC_LEN);
    let k = keys(media_key, kind);
    hmac(&*k.mac, &[&k.iv, ciphertext])
        .verify_truncated_left(mac)
        .map_err(|_| MediaError::BadMac)?;
    let plaintext =
        cbc_decrypt(&k.cipher, &k.iv, ciphertext).map_err(|_| MediaError::DecryptionFailed)?;
    if Sha256::digest(&plaintext).as_slice() != file_sha256 {
        return Err(MediaError::HashMismatch);
    }
    Ok(plaintext)
}
