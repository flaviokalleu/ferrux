//! Quadros binários recebidos pelo WebSocket do WhatsApp.
//!
//! Cada quadro de entrada é `comprimento (3 bytes, big-endian) || carga útil`.
//! Só o primeiro quadro de *saída* leva o cabeçalho `WA` de conexão; o servidor
//! nunca o envia, então a entrada começa direto pelo comprimento. Fontes:
//! whatsmeow `socket/framesocket.go` (processData) e oxidezap
//! `wacore/noise/src/framing.rs` (FrameDecoder); ver `docs/auditoria.md`.
//!
//! Uma mensagem WebSocket pode trazer parte de um quadro ou vários quadros, por
//! isso o leitor guarda apenas o quadro incompleto no fim de cada leitura.

use std::fmt;

/// Bytes do prefixo de comprimento.
pub const FRAME_HEADER_LEN: usize = 3;

/// Maior comprimento que o prefixo de 3 bytes consegue declarar (2^24 - 1).
///
/// É o limite do protocolo; o limite local de segurança pode ser menor.
pub const PROTOCOL_MAX_FRAME_LEN: usize = (1 << 24) - 1;

/// Resultado de [`decode_frame`] sobre um buffer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Decoded<'a> {
    /// Quadro completo: `payload` é a carga útil e `consumed` inclui o prefixo.
    Frame { payload: &'a [u8], consumed: usize },
    /// Faltam pelo menos `needed` bytes para concluir o quadro atual.
    Incomplete { needed: usize },
}

// Não imprime a carga útil: ela pode conter dados privados.
impl fmt::Debug for Decoded<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Frame { payload, consumed } => f
                .debug_struct("Frame")
                .field("payload_len", &payload.len())
                .field("consumed", consumed)
                .finish(),
            Self::Incomplete { needed } => f
                .debug_struct("Incomplete")
                .field("needed", needed)
                .finish(),
        }
    }
}

/// Falhas da camada de quadros. Após qualquer uma delas o fluxo está
/// dessincronizado e a conexão deve ser encerrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FrameError {
    /// O prefixo declara mais bytes que o limite local configurado.
    FrameTooLarge { declared: usize, limit: usize },
    /// O fluxo terminou com um quadro incompleto.
    UnexpectedEof { buffered: usize },
    /// Limite local fora de `1..=PROTOCOL_MAX_FRAME_LEN`.
    InvalidLimit { requested: usize },
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FrameTooLarge { declared, limit } => {
                write!(
                    f,
                    "quadro declara {declared} bytes, acima do limite de {limit}"
                )
            }
            Self::UnexpectedEof { buffered } => {
                write!(
                    f,
                    "fluxo terminou no meio de um quadro ({buffered} bytes pendentes)"
                )
            }
            Self::InvalidLimit { requested } => write!(
                f,
                "limite de quadro {requested} fora de 1..={PROTOCOL_MAX_FRAME_LEN}"
            ),
        }
    }
}

impl std::error::Error for FrameError {}

/// Lê o comprimento declarado e rejeita o excesso antes de qualquer cópia do corpo.
fn declared_len(header: [u8; FRAME_HEADER_LEN], limit: usize) -> Result<usize, FrameError> {
    let declared =
        usize::from(header[0]) << 16 | usize::from(header[1]) << 8 | usize::from(header[2]);
    if declared > limit {
        return Err(FrameError::FrameTooLarge { declared, limit });
    }
    Ok(declared)
}

/// Decodifica o primeiro quadro de `buf` sem copiar nem alocar.
///
/// Os bytes depois de `consumed` ficam intactos para a próxima chamada.
pub fn decode_frame(buf: &[u8], limit: usize) -> Result<Decoded<'_>, FrameError> {
    let Some((header, rest)) = buf.split_first_chunk::<FRAME_HEADER_LEN>() else {
        return Ok(Decoded::Incomplete {
            needed: FRAME_HEADER_LEN - buf.len(),
        });
    };
    let len = declared_len(*header, limit)?;
    match rest.get(..len) {
        Some(payload) => Ok(Decoded::Frame {
            payload,
            consumed: FRAME_HEADER_LEN + len,
        }),
        None => Ok(Decoded::Incomplete {
            needed: len - rest.len(),
        }),
    }
}

/// Monta um quadro de saída: `intro` (só no primeiro quadro da conexão, o
/// cabeçalho `WA` e o roteamento), o comprimento em 3 bytes e a carga.
pub fn encode_frame(payload: &[u8], intro: Option<&[u8]>) -> Result<Vec<u8>, FrameError> {
    if payload.len() > PROTOCOL_MAX_FRAME_LEN {
        return Err(FrameError::FrameTooLarge {
            declared: payload.len(),
            limit: PROTOCOL_MAX_FRAME_LEN,
        });
    }
    let intro = intro.unwrap_or_default();
    let mut out = Vec::with_capacity(intro.len() + FRAME_HEADER_LEN + payload.len());
    out.extend_from_slice(intro);
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes()[1..]);
    out.extend_from_slice(payload);
    Ok(out)
}

/// Remonta quadros a partir de leituras de tamanho arbitrário.
///
/// Guarda no máximo um quadro incompleto, ou seja, até
/// `FRAME_HEADER_LEN + limite - 1` bytes, e só cresce com bytes recebidos.
pub struct FrameReader {
    limit: usize,
    partial: Vec<u8>,
}

impl FrameReader {
    /// Leitor com limite local igual ao do protocolo.
    pub fn new() -> Self {
        Self {
            limit: PROTOCOL_MAX_FRAME_LEN,
            partial: Vec::new(),
        }
    }

    /// Leitor com limite local menor que o do protocolo.
    pub fn with_limit(limit: usize) -> Result<Self, FrameError> {
        if limit == 0 || limit > PROTOCOL_MAX_FRAME_LEN {
            return Err(FrameError::InvalidLimit { requested: limit });
        }
        Ok(Self {
            limit,
            partial: Vec::new(),
        })
    }

    /// Bytes guardados de um quadro ainda incompleto.
    pub fn buffered_len(&self) -> usize {
        self.partial.len()
    }

    /// Recebe uma leitura e devolve, em ordem, os quadros que ela completa.
    ///
    /// Em erro o estado do leitor fica como estava antes da chamada.
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Vec<u8>>, FrameError> {
        // Valida tudo antes de alterar o estado, para não haver mudança parcial.
        let completes_partial = if self.partial.is_empty() {
            Some(0)
        } else {
            self.bytes_to_complete_partial(chunk)?
        };
        let Some(prefix) = completes_partial else {
            self.partial.extend_from_slice(chunk);
            return Ok(Vec::new());
        };
        let rest = &chunk[prefix..];
        let mut payloads = Vec::new();
        let mut offset = 0;
        while let Decoded::Frame { payload, consumed } = decode_frame(&rest[offset..], self.limit)?
        {
            payloads.push(payload);
            offset += consumed;
        }

        let mut frames = Vec::with_capacity(payloads.len() + 1);
        if prefix > 0 {
            self.partial.extend_from_slice(&chunk[..prefix]);
            // `take` devolve a alocação ao quadro e deixa o leitor sem capacidade retida.
            self.partial.drain(..FRAME_HEADER_LEN);
            frames.push(std::mem::take(&mut self.partial));
        }
        frames.extend(payloads.into_iter().map(<[u8]>::to_vec));
        self.partial.extend_from_slice(&rest[offset..]);
        Ok(frames)
    }

    /// Encerra a leitura; falha se o fluxo parou no meio de um quadro.
    pub fn finish(self) -> Result<(), FrameError> {
        match self.partial.len() {
            0 => Ok(()),
            buffered => Err(FrameError::UnexpectedEof { buffered }),
        }
    }

    /// Quantos bytes de `chunk` completam o quadro guardado, ou `None` se não bastam.
    fn bytes_to_complete_partial(&self, chunk: &[u8]) -> Result<Option<usize>, FrameError> {
        let header_have = self.partial.len().min(FRAME_HEADER_LEN);
        let header_need = FRAME_HEADER_LEN - header_have;
        let Some(header_tail) = chunk.get(..header_need) else {
            return Ok(None);
        };
        let mut header = [0; FRAME_HEADER_LEN];
        header[..header_have].copy_from_slice(&self.partial[..header_have]);
        header[header_have..].copy_from_slice(header_tail);
        let len = declared_len(header, self.limit)?;
        let body_have = self.partial.len() - header_have;
        let needed = header_need + (len - body_have);
        Ok((chunk.len() >= needed).then_some(needed))
    }
}

impl Default for FrameReader {
    fn default() -> Self {
        Self::new()
    }
}

// Não imprime os bytes guardados: podem conter dados privados.
impl fmt::Debug for FrameReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FrameReader")
            .field("limit", &self.limit)
            .field("buffered_len", &self.partial.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excesso_rejeitado_sem_reservar_memoria() {
        let mut reader = FrameReader::with_limit(8).unwrap();
        assert_eq!(
            reader.push(&[0, 0, 9, 1, 2]),
            Err(FrameError::FrameTooLarge {
                declared: 9,
                limit: 8
            })
        );
        assert_eq!(reader.partial.capacity(), 0);
    }

    #[test]
    fn quadro_grande_incompleto_so_guarda_o_recebido() {
        let mut reader = FrameReader::new();
        assert!(reader.push(&[0xFF, 0xFF, 0xFF, 7]).unwrap().is_empty());
        assert!(reader.partial.capacity() < 1024);
    }
}
