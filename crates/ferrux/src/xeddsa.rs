//! Verificação de assinaturas XEdDSA (especificação do Signal) com chave
//! pública Montgomery X25519. Mesmo algoritmo de go.mau.fi/libsignal
//! `ecc.VerifySignature`, usado pelo whatsmeow no certificado do servidor.

use curve25519_dalek::edwards::EdwardsPoint;
use curve25519_dalek::montgomery::MontgomeryPoint;
use curve25519_dalek::scalar::Scalar;
use sha2::{Digest, Sha512};

/// `u` precisa ser menor que p = 2^255 - 19 (especificação XEdDSA, `xeddsa_verify`).
fn is_canonical_u(u: &[u8; 32]) -> bool {
    let top_bit_clear = u[31] & 0x80 == 0;
    let at_least_p = u[31] == 0x7F && u[1..31].iter().all(|&b| b == 0xFF) && u[0] >= 0xED;
    top_bit_clear && !at_least_p
}

/// Confere `signature` (R || s, com o bit de sinal de A no último byte) sobre `message`.
pub fn verify(public: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
    if !is_canonical_u(public) {
        return false;
    }
    let sign_bit = signature[63] >> 7;
    let Some(a) = MontgomeryPoint(*public).to_edwards(sign_bit) else {
        return false;
    };
    let (r, s) = signature.split_at(32);
    let mut s_bytes = [0; 32];
    s_bytes.copy_from_slice(s);
    s_bytes[31] &= 0x7F;
    // s >= 2^253 é rejeitado pela especificação.
    if s_bytes[31] & 0xE0 != 0 {
        return false;
    }
    let s = Scalar::from_bytes_mod_order(s_bytes);
    let digest = Sha512::new()
        .chain_update(r)
        .chain_update(a.compress().as_bytes())
        .chain_update(message)
        .finalize();
    let mut wide = [0; 64];
    wide.copy_from_slice(&digest);
    let h = Scalar::from_bytes_mod_order_wide(&wide);
    let r_check = EdwardsPoint::vartime_double_scalar_mul_basepoint(&h, &-a, &s);
    r_check.compress().as_bytes() == r
}
