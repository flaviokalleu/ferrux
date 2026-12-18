use std::borrow::Cow;

use miniz_oxide::inflate::{TINFLStatus, decompress_to_vec_zlib_with_limit};

use super::BinaryError;

/// Bit do byte de formato que indica corpo comprimido com zlib
/// (whatsmeow `binary/unpack.go`, oxidezap `wacore/binary/src/util.rs`).
const FORMAT_COMPRESSED: u8 = 0x02;

/// Limite local do nó descomprimido (16 MiB, o mesmo do oxidezap). O protocolo
/// não define um; sem limite, poucos bytes comprimidos esgotariam a memória.
pub const MAX_UNPACKED_LEN: usize = 16 * 1024 * 1024;

/// Retira o byte de formato do corpo decifrado de um quadro e, se indicado,
/// descomprime o nó sem passar de [`MAX_UNPACKED_LEN`].
pub fn unpack(data: &[u8]) -> Result<Cow<'_, [u8]>, BinaryError> {
    let Some((&format, body)) = data.split_first() else {
        return Err(BinaryError::EmptyPayload);
    };
    if format & FORMAT_COMPRESSED == 0 {
        return Ok(Cow::Borrowed(body));
    }
    decompress_to_vec_zlib_with_limit(body, MAX_UNPACKED_LEN)
        .map(Cow::Owned)
        .map_err(|err| match err.status {
            TINFLStatus::HasMoreOutput => BinaryError::UnpackedTooLarge {
                limit: MAX_UNPACKED_LEN,
            },
            _ => BinaryError::InvalidCompression,
        })
}
