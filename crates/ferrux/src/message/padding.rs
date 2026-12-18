//! Padding do texto claro antes da cifra Signal (whatsmeow `padMessage`,
//! `unpadMessage`): N bytes de valor N, com N entre 1 e 15.

/// Versão do nó `enc` que dispensa padding.
const UNPADDED_ENC_VERSION: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaddingError {
    Empty,
    Invalid,
}

impl std::fmt::Display for PaddingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Empty => "texto claro vazio",
            Self::Invalid => "padding inválido",
        })
    }
}

impl std::error::Error for PaddingError {}

/// Acrescenta o padding. `random` é um byte aleatório novo.
pub fn pad(plaintext: &[u8], random: u8) -> Vec<u8> {
    let n = match random & 0x0F {
        0 => 0x0F,
        n => n,
    };
    let mut out = Vec::with_capacity(plaintext.len() + usize::from(n));
    out.extend_from_slice(plaintext);
    out.resize(plaintext.len() + usize::from(n), n);
    out
}

/// Remove e confere o padding conforme a versão `v` do nó `enc`.
pub fn unpad(plaintext: &[u8], enc_version: u8) -> Result<&[u8], PaddingError> {
    if enc_version == UNPADDED_ENC_VERSION {
        return Ok(plaintext);
    }
    let &last = plaintext.last().ok_or(PaddingError::Empty)?;
    let n = usize::from(last);
    if n == 0 || n > plaintext.len() || plaintext[plaintext.len() - n..].iter().any(|&b| b != last)
    {
        return Err(PaddingError::Invalid);
    }
    Ok(&plaintext[..plaintext.len() - n])
}
