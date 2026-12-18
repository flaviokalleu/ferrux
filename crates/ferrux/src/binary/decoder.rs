use super::tokens::{DOUBLE_BYTE, SINGLE_BYTE};
use super::{AttrValue, BinaryError, Content, Jid, MAX_NODE_DEPTH, Node};

pub(super) const LIST_EMPTY: u8 = 0;
pub(super) const DICTIONARY_0: u8 = 236;
const DICTIONARY_3: u8 = 239;
pub(super) const INTEROP_JID: u8 = 245;
pub(super) const FB_JID: u8 = 246;
pub(super) const AD_JID: u8 = 247;
pub(super) const LIST_8: u8 = 248;
pub(super) const LIST_16: u8 = 249;
pub(super) const JID_PAIR: u8 = 250;
pub(super) const HEX_8: u8 = 251;
pub(super) const BINARY_8: u8 = 252;
pub(super) const BINARY_20: u8 = 253;
pub(super) const BINARY_32: u8 = 254;
pub(super) const NIBBLE_8: u8 = 255;

/// Menor nó possível: tipo de lista, tamanho e tag (3 bytes). Limita a
/// reserva de memória pelo que a entrada ainda pode conter.
const MIN_NODE_LEN: usize = 3;

/// Decodifica um nó e exige que ele ocupe toda a entrada.
pub fn decode_node(data: &[u8]) -> Result<Node, BinaryError> {
    let mut reader = Reader { data, pos: 0 };
    let node = reader.node(0)?;
    match data.len() - reader.pos {
        0 => Ok(node),
        remaining => Err(BinaryError::TrailingBytes { remaining }),
    }
}

/// Valor lido antes de saber em que posição ele será usado.
enum Value {
    Empty,
    Text(String),
    Bytes(Vec<u8>),
    Jid(Jid),
    Nodes(Vec<Node>),
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    fn bytes(&mut self, len: usize) -> Result<&[u8], BinaryError> {
        let end = self
            .pos
            .checked_add(len)
            .filter(|&end| end <= self.data.len())
            .ok_or(BinaryError::UnexpectedEnd { offset: self.pos })?;
        let bytes = &self.data[self.pos..end];
        self.pos = end;
        Ok(bytes)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], BinaryError> {
        let mut out = [0; N];
        out.copy_from_slice(self.bytes(N)?);
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, BinaryError> {
        Ok(self.array::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16, BinaryError> {
        Ok(u16::from_be_bytes(self.array()?))
    }

    fn list_size(&mut self, tag: u8) -> Result<usize, BinaryError> {
        match tag {
            LIST_EMPTY => Ok(0),
            LIST_8 => Ok(usize::from(self.u8()?)),
            LIST_16 => Ok(usize::from(self.u16()?)),
            token => Err(BinaryError::InvalidToken {
                token,
                offset: self.pos - 1,
            }),
        }
    }

    fn node(&mut self, depth: usize) -> Result<Node, BinaryError> {
        let start = self.pos;
        if depth >= MAX_NODE_DEPTH {
            return Err(BinaryError::TooDeep { offset: start });
        }
        let list_tag = self.u8()?;
        if list_tag == LIST_EMPTY {
            return Err(BinaryError::InvalidNode { offset: start });
        }
        let size = self.list_size(list_tag)?;
        if size == 0 {
            return Err(BinaryError::InvalidNode { offset: start });
        }
        let tag = match self.value(true, depth)? {
            Value::Text(tag) if !tag.is_empty() => tag,
            _ => return Err(BinaryError::InvalidNode { offset: start }),
        };

        let attr_count = (size - 1) / 2;
        let mut attrs = Vec::with_capacity(attr_count.min(self.remaining() / 2));
        for _ in 0..attr_count {
            let key_offset = self.pos;
            let Value::Text(key) = self.value(true, depth)? else {
                return Err(BinaryError::InvalidAttrKey { offset: key_offset });
            };
            let value = match self.value(true, depth)? {
                Value::Text(text) => AttrValue::Text(text),
                // Equivale ao `nil` do whatsmeow e ao `null` do Zapo.
                Value::Empty => AttrValue::Text(String::new()),
                Value::Jid(jid) => AttrValue::Jid(jid),
                Value::Bytes(_) | Value::Nodes(_) => {
                    return Err(BinaryError::InvalidNode { offset: key_offset });
                }
            };
            attrs.push((key, value));
        }

        let content = if size % 2 == 1 {
            Content::None
        } else {
            match self.value(false, depth)? {
                Value::Empty => Content::None,
                Value::Text(text) => Content::Text(text),
                Value::Bytes(bytes) => Content::Bytes(bytes),
                Value::Jid(jid) => Content::Jid(jid),
                Value::Nodes(nodes) => Content::Nodes(nodes),
            }
        };
        Ok(Node {
            tag,
            attrs,
            content,
        })
    }

    /// Lê um valor. `as_text` decide se dados binários viram texto (atributos,
    /// tags, partes de JID) ou ficam como bytes (conteúdo).
    fn value(&mut self, as_text: bool, depth: usize) -> Result<Value, BinaryError> {
        let offset = self.pos;
        let tag = self.u8()?;
        match tag {
            LIST_EMPTY => Ok(Value::Empty),
            // Lista só é válida como conteúdo; em tag, atributo ou JID seria
            // também um caminho de recursão fora do controle de profundidade.
            LIST_8 | LIST_16 if as_text => Err(BinaryError::InvalidToken { token: tag, offset }),
            LIST_8 | LIST_16 => {
                let size = self.list_size(tag)?;
                let mut nodes = Vec::with_capacity(size.min(self.remaining() / MIN_NODE_LEN));
                for _ in 0..size {
                    nodes.push(self.node(depth + 1)?);
                }
                Ok(Value::Nodes(nodes))
            }
            BINARY_8 | BINARY_20 | BINARY_32 => {
                let len = match tag {
                    BINARY_8 => usize::from(self.u8()?),
                    // whatsmeow `readInt20` e Zapo `readBinary` ignoram os 4 bits altos.
                    BINARY_20 => {
                        let [a, b, c] = self.array()?;
                        usize::from(a & 0x0F) << 16 | usize::from(b) << 8 | usize::from(c)
                    }
                    _ => u32::from_be_bytes(self.array()?) as usize,
                };
                let bytes = self.bytes(len)?;
                if as_text {
                    let text = std::str::from_utf8(bytes)
                        .map_err(|_| BinaryError::InvalidUtf8 { offset })?;
                    Ok(Value::Text(text.to_owned()))
                } else {
                    Ok(Value::Bytes(bytes.to_vec()))
                }
            }
            JID_PAIR => self.jid_pair(offset).map(Value::Jid),
            AD_JID => {
                let domain_type = self.u8()?;
                let device = self.u8()?;
                let user = self.jid_part(offset)?;
                Ok(Value::Jid(Jid::Device {
                    user,
                    domain_type,
                    device,
                }))
            }
            FB_JID => {
                let user = self.jid_part(offset)?;
                let device = self.u16()?;
                self.expect_server("msgr", offset)?;
                Ok(Value::Jid(Jid::Messenger { user, device }))
            }
            INTEROP_JID => {
                let user = self.jid_part(offset)?;
                let device = self.u16()?;
                let integrator = self.u16()?;
                self.expect_server("interop", offset)?;
                Ok(Value::Jid(Jid::Interop {
                    user,
                    device,
                    integrator,
                }))
            }
            NIBBLE_8 | HEX_8 => self.packed(tag, offset).map(Value::Text),
            DICTIONARY_0..=DICTIONARY_3 => {
                let index = usize::from(self.u8()?);
                let dictionary = usize::from(tag - DICTIONARY_0);
                Ok(Value::Text(DOUBLE_BYTE[dictionary][index].to_owned()))
            }
            token => match SINGLE_BYTE.get(usize::from(token)) {
                Some(text) => Ok(Value::Text((*text).to_owned())),
                None => Err(BinaryError::InvalidToken { token, offset }),
            },
        }
    }

    fn jid_pair(&mut self, offset: usize) -> Result<Jid, BinaryError> {
        let user = match self.value(true, 0)? {
            Value::Empty => None,
            Value::Text(user) => Some(user),
            _ => return Err(BinaryError::InvalidJid { offset }),
        };
        let server = self.jid_part(offset)?;
        Ok(Jid::Pair { user, server })
    }

    /// Parte textual obrigatória de um JID (usuário ou servidor).
    fn jid_part(&mut self, offset: usize) -> Result<String, BinaryError> {
        match self.value(true, 0)? {
            Value::Text(text) => Ok(text),
            _ => Err(BinaryError::InvalidJid { offset }),
        }
    }

    fn expect_server(&mut self, expected: &str, offset: usize) -> Result<(), BinaryError> {
        if self.jid_part(offset)? == expected {
            Ok(())
        } else {
            Err(BinaryError::InvalidJid { offset })
        }
    }

    /// `NIBBLE_8`/`HEX_8`: byte de início (bit 7 = tamanho ímpar, bits 0..6 =
    /// bytes compactados), depois dois caracteres por byte. Com tamanho ímpar o
    /// último nibble é enchimento e é descartado (whatsmeow `readPacked8`).
    fn packed(&mut self, tag: u8, offset: usize) -> Result<String, BinaryError> {
        let start = self.u8()?;
        let count = usize::from(start & 0x7F);
        let odd = start & 0x80 != 0;
        if odd && count == 0 {
            return Err(BinaryError::InvalidPacked { offset });
        }
        let packed = self.bytes(count)?;
        let char_count = count * 2 - usize::from(odd);
        let mut out = String::with_capacity(char_count);
        for nibble in packed
            .iter()
            .flat_map(|b| [b >> 4, b & 0x0F])
            .take(char_count)
        {
            let ch = match (tag, nibble) {
                (_, 0..=9) => char::from(b'0' + nibble),
                (NIBBLE_8, 10) => '-',
                (NIBBLE_8, 11) => '.',
                (NIBBLE_8, 12) => ':',
                (HEX_8, 10..=15) => char::from(b'A' + nibble - 10),
                _ => return Err(BinaryError::InvalidPacked { offset }),
            };
            out.push(ch);
        }
        Ok(out)
    }
}
