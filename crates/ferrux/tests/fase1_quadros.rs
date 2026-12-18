//! Aceite da fase 1: leitura local de quadros de entrada, sem rede nem conta.
//!
//! Vetores independentes (não gerados pelo Ferrux), ver `docs/auditoria.md`:
//! - `OXIDEZAP_DOIS_QUADROS`: oxidezap/whatsapp-rust @ 22b6899c,
//!   `wacore/noise/src/framing.rs`, teste `test_frame_decoder_multiple_frames` (MIT).
//! - `OXIDEZAP_DIVIDIDO_*`: mesmo arquivo, teste `test_frame_decoder` (MIT).

use ferrux::{Decoded, FrameError, FrameReader, PROTOCOL_MAX_FRAME_LEN, decode_frame};

const OXIDEZAP_DOIS_QUADROS: [u8; 11] = [0, 0, 2, 0xAA, 0xBB, 0, 0, 3, 0xCC, 0xDD, 0xEE];
const OXIDEZAP_DIVIDIDO_1: [u8; 5] = [0, 0, 5, 1, 2];
const OXIDEZAP_DIVIDIDO_2: [u8; 3] = [3, 4, 5];

#[test]
fn cenario1_quadro_valido_de_fonte_independente() {
    let buf = &OXIDEZAP_DOIS_QUADROS[..5];
    assert_eq!(
        decode_frame(buf, PROTOCOL_MAX_FRAME_LEN),
        Ok(Decoded::Frame {
            payload: &[0xAA, 0xBB],
            consumed: 5
        })
    );

    let mut reader = FrameReader::new();
    assert_eq!(reader.push(buf), Ok(vec![vec![0xAA, 0xBB]]));
    assert_eq!(reader.buffered_len(), 0);
    assert_eq!(reader.finish(), Ok(()));
}

#[test]
fn cenario2_corpo_dividido_entre_leituras() {
    let mut reader = FrameReader::new();
    assert_eq!(reader.push(&OXIDEZAP_DIVIDIDO_1), Ok(vec![]));
    assert_eq!(reader.buffered_len(), 5);
    assert_eq!(
        reader.push(&OXIDEZAP_DIVIDIDO_2),
        Ok(vec![vec![1, 2, 3, 4, 5]])
    );
    assert_eq!(reader.buffered_len(), 0);

    assert_eq!(
        decode_frame(&OXIDEZAP_DIVIDIDO_1, PROTOCOL_MAX_FRAME_LEN),
        Ok(Decoded::Incomplete { needed: 3 })
    );
}

#[test]
fn cenario2_cabecalho_dividido_em_qualquer_ponto() {
    let wire = OXIDEZAP_DOIS_QUADROS;
    let esperado = vec![vec![0xAA, 0xBB], vec![0xCC, 0xDD, 0xEE]];
    // Todas as divisões em duas e em três leituras dão os mesmos quadros.
    for a in 0..=wire.len() {
        for b in a..=wire.len() {
            let mut reader = FrameReader::new();
            let mut frames = reader.push(&wire[..a]).unwrap();
            frames.extend(reader.push(&wire[a..b]).unwrap());
            frames.extend(reader.push(&wire[b..]).unwrap());
            assert_eq!(frames, esperado, "divisão em {a} e {b}");
            assert_eq!(reader.finish(), Ok(()));
        }
    }

    for &header in &[&[0u8][..], &[0, 0][..]] {
        assert_eq!(
            decode_frame(header, PROTOCOL_MAX_FRAME_LEN),
            Ok(Decoded::Incomplete {
                needed: 3 - header.len()
            })
        );
    }
}

#[test]
fn cenario2_byte_a_byte() {
    let mut reader = FrameReader::new();
    let mut frames = Vec::new();
    for byte in OXIDEZAP_DOIS_QUADROS {
        frames.extend(reader.push(&[byte]).unwrap());
    }
    assert_eq!(frames, vec![vec![0xAA, 0xBB], vec![0xCC, 0xDD, 0xEE]]);
}

#[test]
fn cenario3_dois_quadros_concatenados() {
    let wire = &OXIDEZAP_DOIS_QUADROS;
    let Ok(Decoded::Frame { payload, consumed }) = decode_frame(wire, PROTOCOL_MAX_FRAME_LEN)
    else {
        panic!("primeiro quadro deveria estar completo");
    };
    assert_eq!(payload, &[0xAA, 0xBB]);
    assert_eq!(consumed, 5);
    assert_eq!(&wire[consumed..], &[0, 0, 3, 0xCC, 0xDD, 0xEE]);
    assert_eq!(
        decode_frame(&wire[consumed..], PROTOCOL_MAX_FRAME_LEN),
        Ok(Decoded::Frame {
            payload: &[0xCC, 0xDD, 0xEE],
            consumed: 6
        })
    );

    let mut reader = FrameReader::new();
    assert_eq!(
        reader.push(wire),
        Ok(vec![vec![0xAA, 0xBB], vec![0xCC, 0xDD, 0xEE]])
    );
}

#[test]
fn cenario3_quadro_completo_seguido_de_parte_do_proximo() {
    let mut reader = FrameReader::new();
    assert_eq!(
        reader.push(&OXIDEZAP_DOIS_QUADROS[..7]),
        Ok(vec![vec![0xAA, 0xBB]])
    );
    assert_eq!(reader.buffered_len(), 2);
    assert_eq!(
        reader.push(&OXIDEZAP_DOIS_QUADROS[7..]),
        Ok(vec![vec![0xCC, 0xDD, 0xEE]])
    );
}

#[test]
fn cenario4_limite_local_aceito_e_excesso_rejeitado() {
    let mut reader = FrameReader::with_limit(4).unwrap();
    assert_eq!(
        reader.push(&[0, 0, 4, 1, 2, 3, 4]),
        Ok(vec![vec![1, 2, 3, 4]])
    );

    let mut reader = FrameReader::with_limit(4).unwrap();
    assert_eq!(
        reader.push(&[0, 0, 5, 1, 2, 3, 4, 5]),
        Err(FrameError::FrameTooLarge {
            declared: 5,
            limit: 4
        })
    );
    assert_eq!(reader.buffered_len(), 0);
}

#[test]
fn cenario4_excesso_rejeitado_quando_o_cabecalho_chega_dividido() {
    let mut reader = FrameReader::with_limit(4).unwrap();
    assert_eq!(reader.push(&[0, 0]), Ok(vec![]));
    assert_eq!(
        reader.push(&[5]),
        Err(FrameError::FrameTooLarge {
            declared: 5,
            limit: 4
        })
    );
    // Sem alteração parcial: o leitor continua só com os dois bytes anteriores.
    assert_eq!(reader.buffered_len(), 2);
}

#[test]
fn cenario4_limite_do_protocolo() {
    // 0xFFFFFF é o maior valor de 3 bytes: aceito como pendente, sem erro.
    let mut reader = FrameReader::new();
    assert_eq!(reader.push(&[0xFF, 0xFF, 0xFF, 1]), Ok(vec![]));
    assert_eq!(
        decode_frame(&[0xFF, 0xFF, 0xFF, 1], PROTOCOL_MAX_FRAME_LEN),
        Ok(Decoded::Incomplete {
            needed: PROTOCOL_MAX_FRAME_LEN - 1
        })
    );

    assert!(FrameReader::with_limit(PROTOCOL_MAX_FRAME_LEN).is_ok());
    assert_eq!(
        FrameReader::with_limit(PROTOCOL_MAX_FRAME_LEN + 1).unwrap_err(),
        FrameError::InvalidLimit {
            requested: PROTOCOL_MAX_FRAME_LEN + 1
        }
    );
    assert_eq!(
        FrameReader::with_limit(0).unwrap_err(),
        FrameError::InvalidLimit { requested: 0 }
    );
}

#[test]
fn cenario4_quadro_no_limite_do_protocolo_completo() {
    let mut wire = vec![0xFF, 0xFF, 0xFF];
    wire.resize(3 + PROTOCOL_MAX_FRAME_LEN, 0x5A);
    let mut reader = FrameReader::new();
    let frames = reader.push(&wire).unwrap();
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].len(), PROTOCOL_MAX_FRAME_LEN);
}

#[test]
fn cenario5_fim_do_fluxo_no_meio_do_quadro() {
    let mut reader = FrameReader::new();
    reader.push(&OXIDEZAP_DIVIDIDO_1).unwrap();
    assert_eq!(
        reader.finish(),
        Err(FrameError::UnexpectedEof { buffered: 5 })
    );

    let mut reader = FrameReader::new();
    reader.push(&[0]).unwrap();
    assert_eq!(
        reader.finish(),
        Err(FrameError::UnexpectedEof { buffered: 1 })
    );
}

#[test]
fn cenario5_entrada_invalida_retorna_erro_sem_perder_estado() {
    let mut reader = FrameReader::with_limit(3).unwrap();
    // Primeiro quadro válido, segundo declara 4 bytes (> limite 3).
    let wire = [0, 0, 2, 0xAA, 0xBB, 0, 0, 4, 1, 2, 3, 4];
    let err = reader.push(&wire).unwrap_err();
    assert_eq!(
        err,
        FrameError::FrameTooLarge {
            declared: 4,
            limit: 3
        }
    );
    assert_eq!(reader.buffered_len(), 0);
    assert!(!err.to_string().is_empty());

    // Debug nunca expõe a carga útil.
    let debug = format!("{:?}", decode_frame(&[0, 0, 1, 0x42], 3));
    assert!(debug.contains("payload_len"), "{debug}");
    assert!(!debug.contains("66"), "{debug}");
}

#[test]
fn quadro_vazio_e_entrada_vazia() {
    let mut reader = FrameReader::new();
    assert_eq!(reader.push(&[]), Ok(vec![]));
    assert_eq!(reader.push(&[0, 0, 0]), Ok(vec![vec![]]));
    assert_eq!(reader.finish(), Ok(()));
}

/// Quadros de saída: vetores de oxidezap `framing.rs` (`test_encode_frame_no_header`,
/// `test_encode_frame_with_header`, MIT).
#[test]
fn quadro_de_saida_com_e_sem_cabecalho() {
    use ferrux::encode_frame;
    assert_eq!(
        encode_frame(&[1, 2, 3, 4, 5], None),
        Ok(vec![0, 0, 5, 1, 2, 3, 4, 5])
    );
    assert_eq!(
        encode_frame(&[1, 2, 3], Some(&[0xAA, 0xBB])),
        Ok(vec![0xAA, 0xBB, 0, 0, 3, 1, 2, 3])
    );
    let max = vec![0; PROTOCOL_MAX_FRAME_LEN];
    assert_eq!(encode_frame(&max, None).unwrap()[..3], [0xFF, 0xFF, 0xFF]);
    let over = vec![0; PROTOCOL_MAX_FRAME_LEN + 1];
    assert_eq!(
        encode_frame(&over, None),
        Err(FrameError::FrameTooLarge {
            declared: PROTOCOL_MAX_FRAME_LEN + 1,
            limit: PROTOCOL_MAX_FRAME_LEN
        })
    );
}
