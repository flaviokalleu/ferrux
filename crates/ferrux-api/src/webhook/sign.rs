//! Assinatura dos webhooks: HMAC-SHA256 sobre `"{timestamp}.{corpo}"`, enviada
//! em `x-ferrux-signature: v1=<hex>` com `x-ferrux-timestamp` e
//! `x-ferrux-event-id`. O receptor recusa assinatura errada, horário fora da
//! janela e evento repetido.

use std::collections::HashMap;

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use crate::hex;

pub const SIGNATURE_HEADER: &str = "x-ferrux-signature";
pub const TIMESTAMP_HEADER: &str = "x-ferrux-timestamp";
pub const EVENT_ID_HEADER: &str = "x-ferrux-event-id";
/// Diferença máxima de relógio aceita, em segundos.
pub const TOLERANCE_SECS: u64 = 300;

fn mac(secret: &[u8], timestamp: u64, body: &[u8]) -> Hmac<Sha256> {
    let mut mac =
        <Hmac<Sha256> as KeyInit>::new_from_slice(secret).expect("HMAC aceita qualquer chave");
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(body);
    mac
}

pub fn sign(secret: &[u8], timestamp: u64, body: &[u8]) -> String {
    format!(
        "v1={}",
        hex::encode(&mac(secret, timestamp, body).finalize().into_bytes())
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureError {
    Malformed,
    Expired,
    BadSignature,
    Replayed,
}

/// Lado receptor: confere assinatura e janela, depois lembra o evento até a
/// janela passar.
#[derive(Debug, Default)]
pub struct Verifier {
    seen: HashMap<String, u64>,
}

impl Verifier {
    pub fn verify(
        &mut self,
        secret: &[u8],
        event_id: &str,
        timestamp: &str,
        signature: &str,
        body: &[u8],
        now: u64,
    ) -> Result<(), SignatureError> {
        let timestamp: u64 = timestamp.parse().map_err(|_| SignatureError::Malformed)?;
        let given = signature
            .strip_prefix("v1=")
            .and_then(hex::decode)
            .ok_or(SignatureError::Malformed)?;
        if now.abs_diff(timestamp) > TOLERANCE_SECS {
            return Err(SignatureError::Expired);
        }
        mac(secret, timestamp, body)
            .verify_slice(&given)
            .map_err(|_| SignatureError::BadSignature)?;
        self.seen
            .retain(|_, at| now.abs_diff(*at) <= TOLERANCE_SECS);
        if self.seen.insert(event_id.to_owned(), timestamp).is_some() {
            return Err(SignatureError::Replayed);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assina_confere_e_recusa_alteracoes() {
        let body = br#"{"type":"message.queued"}"#;
        let sig = sign(b"segredo", 1000, body);
        let mut v = Verifier::default();
        assert_eq!(v.verify(b"segredo", "e1", "1000", &sig, body, 1010), Ok(()));
        assert_eq!(
            v.verify(b"segredo", "e1", "1000", &sig, body, 1010),
            Err(SignatureError::Replayed)
        );
        assert_eq!(
            v.verify(b"outro", "e2", "1000", &sig, body, 1010),
            Err(SignatureError::BadSignature)
        );
        assert_eq!(
            v.verify(b"segredo", "e3", "1001", &sig, body, 1010),
            Err(SignatureError::BadSignature)
        );
        assert_eq!(
            v.verify(b"segredo", "e4", "1000", &sig, b"{}", 1010),
            Err(SignatureError::BadSignature)
        );
        assert_eq!(
            v.verify(
                b"segredo",
                "e5",
                "1000",
                &sig,
                body,
                1000 + TOLERANCE_SECS + 1
            ),
            Err(SignatureError::Expired)
        );
        assert_eq!(
            v.verify(b"segredo", "e6", "x", &sig, body, 1010),
            Err(SignatureError::Malformed)
        );
        assert_eq!(
            v.verify(b"segredo", "e7", "1000", "v1=zz", body, 1010),
            Err(SignatureError::Malformed)
        );
    }
}
