//! Cifra de mídia comparada byte a byte com o whatsmeow
//! (`tests/fixtures/whatsmeow_media.tsv`) e recusas de integridade.

use ferrux::media::{MediaError, MediaKind, decrypt_media, encrypt_media};

const KINDS: [MediaKind; 8] = [
    MediaKind::Image,
    MediaKind::Video,
    MediaKind::Audio,
    MediaKind::Document,
    MediaKind::History,
    MediaKind::AppState,
    MediaKind::StickerPack,
    MediaKind::LinkThumbnail,
];
const MAX: usize = 1 << 20;

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn fixture() -> ([u8; 32], Vec<u8>, Vec<Vec<Vec<u8>>>) {
    let mut lines = include_str!("fixtures/whatsmeow_media.tsv").lines();
    let field = |l: &str| hex(l.split('\t').nth(1).unwrap());
    let key = field(lines.next().unwrap()).try_into().unwrap();
    let plaintext = field(lines.next().unwrap());
    let rows = lines
        .map(|l| l.split('\t').skip(1).map(hex).collect())
        .collect();
    (key, plaintext, rows)
}

#[test]
fn cifra_igual_ao_whatsmeow_em_todos_os_tipos() {
    let (key, plaintext, rows) = fixture();
    assert_eq!(rows.len(), KINDS.len());
    for (kind, row) in KINDS.iter().zip(&rows) {
        let enc = encrypt_media(&plaintext, &key, *kind);
        assert_eq!(enc.data, row[0], "{kind:?}");
        assert_eq!(enc.file_enc_sha256.as_slice(), row[1], "{kind:?}");
        assert_eq!(enc.file_sha256.as_slice(), row[2], "{kind:?}");
        assert_eq!(enc.file_length, plaintext.len() as u64);
        let back = decrypt_media(
            &row[0],
            &key,
            *kind,
            &enc.file_enc_sha256,
            &enc.file_sha256,
            MAX,
        )
        .unwrap();
        assert_eq!(back, plaintext);
    }
}

#[test]
fn recusa_midia_adulterada_ou_fora_do_limite() {
    let (key, plaintext, _) = fixture();
    let enc = encrypt_media(&plaintext, &key, MediaKind::Image);
    let dec = |data: &[u8], kind, enc_hash: &[u8; 32], hash: &[u8; 32], max| {
        decrypt_media(data, &key, kind, enc_hash, hash, max)
    };
    let (eh, h) = (enc.file_enc_sha256, enc.file_sha256);

    assert_eq!(
        dec(&enc.data, MediaKind::Image, &eh, &h, enc.data.len() - 1),
        Err(MediaError::TooLarge)
    );
    assert_eq!(
        dec(&enc.data[..10], MediaKind::Image, &eh, &h, MAX),
        Err(MediaError::TooShort)
    );
    assert_eq!(
        dec(&enc.data, MediaKind::Image, &[0; 32], &h, MAX),
        Err(MediaError::EncryptedHashMismatch)
    );

    // Cifra adulterada com hash recalculado: o MAC barra.
    let mut tampered = enc.data.clone();
    tampered[0] ^= 1;
    let tampered_hash = encrypt_hash(&tampered);
    assert_eq!(
        dec(&tampered, MediaKind::Image, &tampered_hash, &h, MAX),
        Err(MediaError::BadMac)
    );
    // Tipo errado deriva outras chaves: o MAC barra.
    assert_eq!(
        dec(&enc.data, MediaKind::Video, &eh, &h, MAX),
        Err(MediaError::BadMac)
    );
    // Hash do arquivo decifrado diferente do anunciado.
    assert_eq!(
        dec(&enc.data, MediaKind::Image, &eh, &[0; 32], MAX),
        Err(MediaError::HashMismatch)
    );
    assert!(!format!("{enc:?}").contains("data"));
}

fn encrypt_hash(data: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(data).into()
}
