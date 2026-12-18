//! Código de pareamento contra o código do whatsmeow
//! (`fixtures/whatsmeow_pair_code.tsv`).

use ferrux::KeyPair;
use ferrux::auth::{
    FinishRandom, PairCodeError, companion_finish, companion_hello, normalize_phone,
};

const VECTORS: &str = include_str!("fixtures/whatsmeow_pair_code.tsv");
const PAIR: &str = include_str!("fixtures/whatsmeow_pair.tsv");

fn find(file: &str, name: &str) -> Vec<u8> {
    let hex = file
        .lines()
        .find_map(|l| l.strip_prefix(name).and_then(|r| r.strip_prefix('\t')))
        .unwrap_or_else(|| panic!("vetor {name} ausente"));
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

fn v(name: &str) -> Vec<u8> {
    find(VECTORS, name)
}

fn finish_random() -> FinishRandom {
    let r = v("companion_finish_random");
    FinishRandom {
        adv_secret: r[..32].try_into().unwrap(),
        bundle_salt: r[32..64].try_into().unwrap(),
        bundle_nonce: r[64..76].try_into().unwrap(),
    }
}

#[test]
fn codigo_de_pareamento_igual_ao_whatsmeow() {
    // Ordem do whatsmeow: chave efêmera (32), sal (32), IV (16), código (5).
    let r = v("companion_hello_random");
    let ephemeral = KeyPair::from_secret_bytes(r[..32].try_into().unwrap());
    let hello = companion_hello(
        &ephemeral,
        r[32..64].try_into().unwrap(),
        r[64..80].try_into().unwrap(),
        r[80..85].try_into().unwrap(),
    );
    let code = String::from_utf8(v("linking_code")).unwrap();
    assert_eq!(hello.code, code);
    assert_eq!(
        hello.display_code(),
        format!("{}-{}", &code[..4], &code[4..])
    );
    assert_eq!(
        hello.wrapped_ephemeral.to_vec(),
        v("companion_wrapped_ephemeral")
    );

    let identity = KeyPair::from_secret_bytes(find(PAIR, "identity_private").try_into().unwrap());
    let primary_identity: [u8; 32] = v("primary_identity_public").try_into().unwrap();
    let finish = companion_finish(
        &code,
        &ephemeral,
        &identity,
        &v("primary_wrapped_ephemeral"),
        &primary_identity,
        &finish_random(),
    )
    .unwrap();
    assert_eq!(finish.adv_secret.to_vec(), v("adv_secret_from_code"));
    assert_eq!(finish.wrapped_key_bundle, v("wrapped_key_bundle"));

    // Código errado: outro segredo ADV, que o pair-success depois recusará.
    let wrong = companion_finish(
        "AAAAAAAA",
        &ephemeral,
        &identity,
        &v("primary_wrapped_ephemeral"),
        &primary_identity,
        &finish_random(),
    );
    assert!(wrong.is_err() || wrong.unwrap().adv_secret.to_vec() != v("adv_secret_from_code"));
    assert_eq!(
        companion_finish(
            &code,
            &ephemeral,
            &identity,
            &[0; 79],
            &primary_identity,
            &finish_random()
        )
        .unwrap_err(),
        PairCodeError::InvalidWrappedKey
    );
}

#[test]
fn numero_de_telefone() {
    assert_eq!(
        normalize_phone("+55 (11) 99999-0000").unwrap(),
        "5511999990000"
    );
    assert_eq!(normalize_phone("123456"), Err(PairCodeError::PhoneTooShort));
    assert_eq!(
        normalize_phone("011999990000"),
        Err(PairCodeError::PhoneNotInternational)
    );
}
