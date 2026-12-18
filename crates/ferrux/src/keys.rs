//! Par de chaves Curve25519 usado pelo Noise e pelo Signal.

use std::fmt;

use curve25519_dalek::constants::ED25519_BASEPOINT_TABLE;
use curve25519_dalek::scalar::Scalar;
use sha2::{Digest, Sha512};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

/// Par de chaves X25519. O segredo é apagado da memória ao ser descartado.
#[derive(Clone)]
pub struct KeyPair {
    secret: StaticSecret,
    public: [u8; 32],
}

impl KeyPair {
    /// Gera um par com o gerador aleatório do sistema operacional.
    pub fn generate() -> Self {
        Self::from_secret(StaticSecret::random())
    }

    /// Reconstrói um par a partir do segredo salvo.
    pub fn from_secret_bytes(secret: [u8; 32]) -> Self {
        let secret = Zeroizing::new(secret);
        Self::from_secret(StaticSecret::from(*secret))
    }

    fn from_secret(secret: StaticSecret) -> Self {
        let public = PublicKey::from(&secret).to_bytes();
        Self { secret, public }
    }

    pub fn public(&self) -> &[u8; 32] {
        &self.public
    }

    /// Segredo para persistência; o chamador deve mantê-lo protegido.
    pub fn secret_bytes(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(self.secret.to_bytes())
    }

    /// Segredo compartilhado X25519, ou `None` se a chave do outro lado tiver
    /// ordem baixa (o resultado não seria contributivo).
    pub(crate) fn dh(&self, their_public: &[u8; 32]) -> Option<Zeroizing<[u8; 32]>> {
        let shared = self.secret.diffie_hellman(&PublicKey::from(*their_public));
        shared
            .was_contributory()
            .then(|| Zeroizing::new(shared.to_bytes()))
    }

    /// Assinatura XEdDSA no formato da libsignal (`curve25519_sign`): R || s,
    /// com o bit de sinal da chave Edwards no último byte. `random` são 64
    /// bytes aleatórios novos a cada assinatura.
    pub fn sign(&self, message: &[u8], random: &[u8; 64]) -> [u8; 64] {
        let secret = self.secret_bytes();
        let mut clamped = Zeroizing::new(*secret);
        clamped[0] &= 248;
        clamped[31] &= 127;
        clamped[31] |= 64;
        let a = Zeroizing::new(Scalar::from_bytes_mod_order(*clamped));
        let public = (&*a * ED25519_BASEPOINT_TABLE).compress().to_bytes();

        let mut diversifier = [0xFF; 32];
        diversifier[0] = 0xFE;
        let r = Zeroizing::new(wide_scalar(
            Sha512::new()
                .chain_update(diversifier)
                .chain_update(*secret)
                .chain_update(message)
                .chain_update(random),
        ));
        let big_r = (&*r * ED25519_BASEPOINT_TABLE).compress().to_bytes();
        let h = wide_scalar(
            Sha512::new()
                .chain_update(big_r)
                .chain_update(public)
                .chain_update(message),
        );
        let s = h * *a + *r;

        let mut signature = [0; 64];
        signature[..32].copy_from_slice(&big_r);
        signature[32..].copy_from_slice(s.as_bytes());
        signature[63] |= public[31] & 0x80;
        signature
    }
}

fn wide_scalar(hash: Sha512) -> Scalar {
    let mut wide = Zeroizing::new([0; 64]);
    wide.copy_from_slice(&hash.finalize());
    Scalar::from_bytes_mod_order_wide(&wide)
}

impl fmt::Debug for KeyPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("KeyPair(..)")
    }
}
