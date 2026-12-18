//! Decodificação do nó binário contra vetores independentes do Zapo (MIT)
//! e entradas adulteradas. Ver `tests/fixtures/NOTICE-zapo.md`.

use ferrux::{AttrValue, BinaryError, Content, Jid, MAX_NODE_DEPTH, Node, decode_node};

const GOLDEN: &str = include_str!("fixtures/zapo_codec_golden.tsv");

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// Mesma forma canônica do gerador do arquivo de vetores.
fn canon(node: &Node) -> String {
    let attrs: Vec<String> = node
        .attrs
        .iter()
        .map(|(key, value)| {
            let value = match value {
                AttrValue::Text(text) => text.clone(),
                AttrValue::Jid(jid) => jid.to_string(),
            };
            format!("{}={}", hex(key.as_bytes()), hex(value.as_bytes()))
        })
        .collect();
    let content = match &node.content {
        Content::None => "-".to_owned(),
        Content::Text(text) => format!("v:{}", hex(text.as_bytes())),
        Content::Bytes(bytes) => format!("v:{}", hex(bytes)),
        Content::Jid(jid) => format!("v:{}", hex(jid.to_string().as_bytes())),
        Content::Nodes(nodes) => {
            format!(
                "[{}]",
                nodes.iter().map(canon).collect::<Vec<_>>().join(";")
            )
        }
    };
    format!(
        "({}|{}|{})",
        hex(node.tag.as_bytes()),
        attrs.join(","),
        content
    )
}

fn golden() -> impl Iterator<Item = (&'static str, Vec<u8>, &'static str)> {
    GOLDEN
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let mut parts = line.split('\t');
            let name = parts.next().unwrap();
            let wire = unhex(parts.next().unwrap());
            (name, wire, parts.next().unwrap())
        })
}

#[test]
fn vetores_golden_do_zapo() {
    // O codificador do Zapo grava "5511999998888:0@s.whatsapp.net" como JID_PAIR
    // sem o ":0" (nos bytes o atributo "deviceZero" é igual a "pn"); o nó de
    // origem do vetor mostra o texto antes dessa normalização.
    let device_zero = (
        hex(b"5511999998888:0@s.whatsapp.net"),
        hex(b"5511999998888@s.whatsapp.net"),
    );
    let mut count = 0;
    for (name, wire, expected) in golden() {
        let node = decode_node(&wire).unwrap_or_else(|err| panic!("{name}: {err}"));
        let expected = expected.replace(&device_zero.0, &device_zero.1);
        assert_eq!(canon(&node), expected, "{name}");
        count += 1;
    }
    assert_eq!(count, 16);
}

#[test]
fn todo_prefixo_truncado_falha_sem_panico() {
    for (name, wire, _) in golden() {
        for cut in 0..wire.len() {
            assert!(
                decode_node(&wire[..cut]).is_err(),
                "{name} cortado em {cut}"
            );
        }
    }
}

#[test]
fn todo_byte_adulterado_nao_causa_panico() {
    for (_, wire, _) in golden().filter(|(_, wire, _)| wire.len() < 600) {
        for i in 0..wire.len() {
            for flip in [0x01, 0x80, 0xFF] {
                let mut bad = wire.clone();
                bad[i] ^= flip;
                let _ = decode_node(&bad);
            }
        }
    }
}

#[test]
fn bytes_sobrando_sao_rejeitados() {
    // <iq/>: LIST_8, tamanho 1, token "iq" (25).
    assert_eq!(
        decode_node(&[248, 1, 25]).map(|n| n.tag),
        Ok("iq".to_owned())
    );
    assert_eq!(
        decode_node(&[248, 1, 25, 0]),
        Err(BinaryError::TrailingBytes { remaining: 1 })
    );
}

#[test]
fn nos_invalidos() {
    assert_eq!(
        decode_node(&[]),
        Err(BinaryError::UnexpectedEnd { offset: 0 })
    );
    assert_eq!(
        decode_node(&[0]),
        Err(BinaryError::InvalidNode { offset: 0 })
    );
    assert_eq!(
        decode_node(&[248, 0]),
        Err(BinaryError::InvalidNode { offset: 0 })
    );
    assert_eq!(
        decode_node(&[248, 1, 240]),
        Err(BinaryError::InvalidToken {
            token: 240,
            offset: 2
        })
    );
    // Chave de atributo que é JID.
    let jid_key = [248, 3, 25, 250, 0, 3, 3];
    assert_eq!(
        decode_node(&jid_key),
        Err(BinaryError::InvalidAttrKey { offset: 3 })
    );
    // Texto binário com UTF-8 inválido no atributo.
    let bad_utf8 = [248, 3, 25, 4, 252, 1, 0xFF];
    assert_eq!(
        decode_node(&bad_utf8),
        Err(BinaryError::InvalidUtf8 { offset: 4 })
    );
    // BINARY_32 declarando 4 GiB sem os bytes: erro, sem reservar memória.
    let huge = [248, 2, 25, 254, 0xFF, 0xFF, 0xFF, 0xFF];
    assert_eq!(
        decode_node(&huge),
        Err(BinaryError::UnexpectedEnd { offset: 8 })
    );
}

#[test]
fn jids_tipados_e_servidor_obrigatorio() {
    // <iq from="msgr-user:7@msgr"> com FB_JID; servidor errado é rejeitado.
    let fb = |server: u8| vec![248, 3, 25, 6, 246, 252, 1, b'u', 0, 7, server];
    let msgr = 204; // token "msgr"
    let node = decode_node(&fb(msgr)).unwrap();
    assert_eq!(
        node.attr("from"),
        Some(&AttrValue::Jid(Jid::Messenger {
            user: "u".into(),
            device: 7
        }))
    );
    assert_eq!(
        decode_node(&fb(3)),
        Err(BinaryError::InvalidJid { offset: 4 })
    );
    // JID_PAIR sem servidor.
    assert_eq!(
        decode_node(&[248, 3, 25, 6, 250, 0, 0]),
        Err(BinaryError::InvalidJid { offset: 4 })
    );
    // Lista como parte de JID é recusada antes de qualquer recursão.
    assert_eq!(
        decode_node(&[248, 3, 25, 6, 250, 248, 1]),
        Err(BinaryError::InvalidToken {
            token: 248,
            offset: 5
        })
    );
}

#[test]
fn texto_compactado_invalido() {
    // NIBBLE_8 com nibble 13 (sem significado).
    assert_eq!(
        decode_node(&[248, 1, 255, 1, 0xD0]),
        Err(BinaryError::InvalidPacked { offset: 2 })
    );
    // Tamanho ímpar com zero bytes.
    assert_eq!(
        decode_node(&[248, 1, 255, 0x80]),
        Err(BinaryError::InvalidPacked { offset: 2 })
    );
    // Tamanho ímpar descarta o enchimento: "1" a partir de 0x1F.
    assert_eq!(
        decode_node(&[248, 1, 255, 0x81, 0x1F]).map(|n| n.tag),
        Ok("1".to_owned())
    );
}

#[test]
fn aninhamento_acima_do_limite_e_rejeitado() {
    // Cada nível: LIST_8, tamanho 2, tag "iq", conteúdo = lista com 1 nó.
    let nested = |levels: usize| {
        let mut wire = Vec::new();
        for _ in 0..levels {
            wire.extend_from_slice(&[248, 2, 25, 248, 1]);
        }
        wire.extend_from_slice(&[248, 1, 25]);
        wire
    };
    assert!(decode_node(&nested(MAX_NODE_DEPTH - 1)).is_ok());
    assert!(matches!(
        decode_node(&nested(MAX_NODE_DEPTH)),
        Err(BinaryError::TooDeep { .. })
    ));
    assert!(matches!(
        decode_node(&nested(100_000)),
        Err(BinaryError::TooDeep { .. })
    ));
}

#[test]
fn debug_nao_expoe_valores() {
    let node = decode_node(&[248, 3, 25, 6, 250, 252, 4, b'5', b'5', b'1', b'1', 3]).unwrap();
    let Some(AttrValue::Jid(jid)) = node.attr("from") else {
        panic!("from deveria ser JID");
    };
    assert_eq!(jid.to_string(), "5511@s.whatsapp.net");
    let debug = format!("{node:?}");
    assert!(!debug.contains("5511"), "{debug}");
}

mod unpack_zlib {
    use super::*;
    use ferrux::{MAX_UNPACKED_LEN, unpack};

    fn nested_children() -> Vec<u8> {
        golden()
            .find(|(name, ..)| *name == "nested children")
            .unwrap()
            .1
    }

    fn with_format(format: u8, body: &[u8]) -> Vec<u8> {
        let mut out = vec![format];
        out.extend_from_slice(body);
        out
    }

    #[test]
    fn sem_compressao_devolve_o_corpo() {
        let node = nested_children();
        assert_eq!(unpack(&with_format(0, &node)).unwrap().as_ref(), &node[..]);
    }

    #[test]
    fn zlib_independente_produz_o_mesmo_no() {
        let compressed = include_bytes!("fixtures/zlib_nested_children.bin");
        let payload = with_format(2, compressed);
        let unpacked = unpack(&payload).unwrap();
        assert_eq!(decode_node(&unpacked), decode_node(&nested_children()));
    }

    #[test]
    fn limite_de_descompressao() {
        let at_limit = include_bytes!("fixtures/zlib_16mib_zeros.bin");
        assert_eq!(
            unpack(&with_format(2, at_limit)).unwrap().len(),
            MAX_UNPACKED_LEN
        );
        let over = include_bytes!("fixtures/zlib_16mib_mais1_zeros.bin");
        assert_eq!(
            unpack(&with_format(2, over)),
            Err(BinaryError::UnpackedTooLarge {
                limit: MAX_UNPACKED_LEN
            })
        );
    }

    #[test]
    fn entradas_invalidas() {
        assert_eq!(unpack(&[]), Err(BinaryError::EmptyPayload));
        assert_eq!(unpack(&[2, 1, 2, 3]), Err(BinaryError::InvalidCompression));
        let compressed = include_bytes!("fixtures/zlib_nested_children.bin");
        for cut in 0..compressed.len() {
            assert!(
                unpack(&with_format(2, &compressed[..cut])).is_err(),
                "cortado em {cut}"
            );
        }
    }
}

mod codificador {
    use super::*;
    use ferrux::{EncodeError, encode_node};

    #[test]
    fn recodifica_os_vetores_golden_byte_a_byte() {
        for (name, wire, _) in golden() {
            let node = decode_node(&wire).unwrap();
            assert_eq!(hex(&encode_node(&node).unwrap()), hex(&wire), "{name}");
        }
    }

    #[test]
    fn nibble_hex_e_texto_vazio() {
        let node = |value: &str| Node {
            tag: "iq".into(),
            attrs: vec![("id".into(), AttrValue::Text(value.into()))],
            content: Content::None,
        };
        // "123" -> NIBBLE_8, 2 bytes, ímpar: 0x12, 0x3F.
        assert_eq!(
            encode_node(&node("123")).unwrap(),
            [248, 3, 25, 8, 255, 0x82, 0x12, 0x3F]
        );
        assert_eq!(
            encode_node(&node("AB")).unwrap(),
            [248, 3, 25, 8, 251, 0x01, 0xAB]
        );
        // Texto vazio vira BINARY_8 de tamanho 0, como no Zapo.
        assert_eq!(encode_node(&node("")).unwrap(), [248, 3, 25, 8, 252, 0]);
        // 128 dígitos passam do limite de compactação.
        let long = "9".repeat(128);
        assert_eq!(encode_node(&node(&long)).unwrap()[4], 252);
        for text in ["123", "AB", "", "3EB0F4", "1.2-3", &long, "texto comum"] {
            let wire = encode_node(&node(text)).unwrap();
            assert_eq!(decode_node(&wire).unwrap(), node(text), "{text}");
        }
    }

    #[test]
    fn tag_vazia_e_lista_grande() {
        let empty = Node {
            tag: String::new(),
            attrs: vec![],
            content: Content::None,
        };
        assert_eq!(encode_node(&empty), Err(EncodeError::EmptyTag));
        let child = Node {
            tag: "iq".into(),
            attrs: vec![],
            content: Content::None,
        };
        let big = Node {
            tag: "iq".into(),
            attrs: vec![],
            content: Content::Nodes(vec![child; 65_536]),
        };
        assert_eq!(
            encode_node(&big),
            Err(EncodeError::ListTooLarge { len: 65_536 })
        );
    }
}
