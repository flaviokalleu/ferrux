//! Chaves de uma `AppStateSyncKey` (whatsmeow `expandAppStateKeys`).

use zeroize::Zeroizing;

use crate::signal::ratchet::hkdf;

/// As cinco chaves derivadas de uma chave de App State.
pub struct AppStateKeys {
    pub(super) index: Zeroizing<[u8; 32]>,
    pub(super) value_encryption: Zeroizing<[u8; 32]>,
    pub(super) value_mac: Zeroizing<[u8; 32]>,
    pub(super) snapshot_mac: Zeroizing<[u8; 32]>,
    pub(super) patch_mac: Zeroizing<[u8; 32]>,
}

impl std::fmt::Debug for AppStateKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AppStateKeys(..)")
    }
}

impl AppStateKeys {
    /// HKDF-SHA256(chave, sem sal, "WhatsApp Mutation Keys", 160).
    pub fn expand(key_data: &[u8]) -> Self {
        let expanded = hkdf::<160>(None, key_data, b"WhatsApp Mutation Keys");
        let part = |i: usize| {
            let mut out = Zeroizing::new([0u8; 32]);
            out.copy_from_slice(&expanded[i * 32..(i + 1) * 32]);
            out
        };
        Self {
            index: part(0),
            value_encryption: part(1),
            value_mac: part(2),
            snapshot_mac: part(3),
            patch_mac: part(4),
        }
    }
}
