//! Mídia: cifra e verificação de arquivos enviados ou baixados do servidor de
//! mídia (whatsmeow `upload.go` `Upload`, `download.go` `downloadAndDecrypt`).

mod crypto;

pub use crypto::{EncryptedMedia, MediaError, MediaKind, decrypt_media, encrypt_media};
