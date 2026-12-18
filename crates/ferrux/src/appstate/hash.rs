//! LTHash (`WhatsApp Patch Integrity`, 128 bytes) e o estado de versão.

use crate::signal::ratchet::hkdf;

const INFO: &[u8] = b"WhatsApp Patch Integrity";

/// Versão e LTHash de uma coleção (`regular`, `regular_high`...).
#[derive(Clone, PartialEq, Eq)]
pub struct HashState {
    pub version: u64,
    pub hash: [u8; 128],
}

impl Default for HashState {
    fn default() -> Self {
        Self {
            version: 0,
            hash: [0; 128],
        }
    }
}

impl std::fmt::Debug for HashState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HashState")
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

fn apply(hash: &mut [u8; 128], item: &[u8], subtract: bool) {
    let expanded = hkdf::<128>(None, item, INFO);
    for (pair, add) in hash
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip(expanded.as_chunks::<2>().0)
    {
        let (x, y) = (u16::from_le_bytes(*pair), u16::from_le_bytes(*add));
        *pair = if subtract {
            x.wrapping_sub(y)
        } else {
            x.wrapping_add(y)
        }
        .to_le_bytes();
    }
}

impl HashState {
    /// Tira os MACs de valor removidos e soma os adicionados
    /// (whatsmeow `SubtractThenAddInPlace`).
    pub(super) fn subtract_then_add(&mut self, removed: &[[u8; 32]], added: &[[u8; 32]]) {
        for item in removed {
            apply(&mut self.hash, item, true);
        }
        for item in added {
            apply(&mut self.hash, item, false);
        }
    }
}
