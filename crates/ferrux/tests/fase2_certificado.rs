//! Certificado Noise do servidor contra a cadeia sintética gerada e aceita pelo
//! whatsmeow (`fixtures/whatsmeow_cert_chain.tsv`).

use ferrux::{CertError, WA_CERT_ROOT_KEY, verify_server_cert};

struct Vector {
    root: [u8; 32],
    leaf_static: [u8; 32],
    chain: Vec<u8>,
    not_before: u64,
    not_after: u64,
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn load() -> Vector {
    let text = include_str!("fixtures/whatsmeow_cert_chain.tsv");
    let get = |name: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(name).and_then(|r| r.strip_prefix('\t')))
            .unwrap()
    };
    Vector {
        root: unhex(get("root_public")).try_into().unwrap(),
        leaf_static: unhex(get("leaf_static_public")).try_into().unwrap(),
        chain: unhex(get("cert_chain")),
        not_before: get("not_before").parse().unwrap(),
        not_after: get("not_after").parse().unwrap(),
    }
}

#[test]
fn cadeia_valida_dentro_da_validade() {
    let v = load();
    for now in [v.not_before, v.not_before + 1, v.not_after] {
        assert_eq!(
            verify_server_cert(&v.chain, &v.leaf_static, &v.root, now),
            Ok(()),
            "{now}"
        );
    }
}

#[test]
fn fora_da_validade() {
    let v = load();
    for now in [v.not_before - 1, v.not_after + 1] {
        assert_eq!(
            verify_server_cert(&v.chain, &v.leaf_static, &v.root, now),
            Err(CertError::Expired)
        );
    }
}

#[test]
fn raiz_errada_ou_chave_estatica_diferente() {
    let v = load();
    let now = v.not_before;
    assert_eq!(
        verify_server_cert(&v.chain, &v.leaf_static, &WA_CERT_ROOT_KEY, now),
        Err(CertError::BadSignature)
    );
    let mut other = v.leaf_static;
    other[0] ^= 1;
    assert_eq!(
        verify_server_cert(&v.chain, &other, &v.root, now),
        Err(CertError::KeyMismatch)
    );
}

#[test]
fn qualquer_byte_adulterado_e_recusado() {
    let v = load();
    for i in 0..v.chain.len() {
        let mut bad = v.chain.clone();
        bad[i] ^= 0x01;
        assert!(
            verify_server_cert(&bad, &v.leaf_static, &v.root, v.not_before).is_err(),
            "byte {i}"
        );
    }
}

#[test]
fn entradas_malformadas() {
    let v = load();
    assert_eq!(
        verify_server_cert(&[], &v.leaf_static, &v.root, 0),
        Err(CertError::MissingField)
    );
    assert_eq!(
        verify_server_cert(&[0xFF], &v.leaf_static, &v.root, 0),
        Err(CertError::Malformed)
    );
    for cut in 1..v.chain.len() {
        assert!(
            verify_server_cert(&v.chain[..cut], &v.leaf_static, &v.root, v.not_before).is_err()
        );
    }
}
