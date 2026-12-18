//! ClientPayload, QR e pair-success contra o código do whatsmeow
//! (`fixtures/whatsmeow_pair.tsv`).

use ferrux::auth::{
    ClientConfig, DeviceRegistration, PAIR_CLIENT_OTHER_WEB, PairError, login_payload,
    pair_device_ack, pair_device_refs, pair_device_sign, pair_error, qr_code, registration_payload,
    verify_pair_success,
};
use ferrux::{AttrValue, Content, KeyPair, Node, decode_node, encode_node};

const VECTORS: &str = include_str!("fixtures/whatsmeow_pair.tsv");

fn v(name: &str) -> Vec<u8> {
    let hex = VECTORS
        .lines()
        .find_map(|l| l.strip_prefix(name).and_then(|r| r.strip_prefix('\t')))
        .unwrap_or_else(|| panic!("vetor {name} ausente"));
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

fn arr<const N: usize>(name: &str) -> [u8; N] {
    v(name).try_into().unwrap()
}

fn key(name: &str) -> KeyPair {
    KeyPair::from_secret_bytes(arr(name))
}

fn text(name: &str) -> String {
    String::from_utf8(v(name)).unwrap()
}

#[test]
fn versao_padrao_igual_ao_whatsmeow() {
    let [a, b, c] = ClientConfig::default().wa_version;
    assert_eq!(format!("{a}.{b}.{c}"), text("wa_version"));
}

#[test]
fn client_payload_de_registro_e_login_iguais_ao_whatsmeow() {
    let config = ClientConfig::default();
    let identity = key("identity_private");
    let spk = key("spk_private");
    let signature = identity.sign(
        &ferrux::signal::serialize_public(spk.public()),
        &arr("spk_sig_random"),
    );
    assert_eq!(signature, arr::<64>("spk_signature"));
    let device = DeviceRegistration {
        registration_id: 0x0102_0304,
        identity_public: *identity.public(),
        signed_pre_key_id: 1,
        signed_pre_key_public: *spk.public(),
        signed_pre_key_signature: signature,
    };
    assert_eq!(
        registration_payload(&config, &device),
        v("registration_payload")
    );
    assert_eq!(
        login_payload(&config, 5_511_999_990_000, 7),
        v("login_payload")
    );
}

#[test]
fn qr_igual_ao_whatsmeow() {
    let qr = qr_code(
        &text("qr_ref"),
        key("noise_private").public(),
        key("identity_private").public(),
        &arr("adv_secret"),
        PAIR_CLIENT_OTHER_WEB,
    );
    assert_eq!(qr, text("qr"));
}

#[test]
fn pair_success_valido_produz_a_mesma_assinatura_do_whatsmeow() {
    let success = verify_pair_success(
        &v("device_identity_container"),
        &arr("adv_secret"),
        &key("identity_private"),
        &arr("device_sig_random"),
    )
    .unwrap();
    assert_eq!(success.account, v("account_with_device_signature"));
    assert_eq!(
        success.self_signed_device_identity,
        v("self_signed_device_identity")
    );
    assert_eq!(success.key_index, 3);
    assert_eq!(
        &success.main_device_identity,
        key("account_private").public()
    );
    assert!(!format!("{success:?}").contains("account"));

    // A resposta passa pelo codificador binário e volta igual.
    let reply = pair_device_sign("abc.1", &success);
    assert_eq!(decode_node(&encode_node(&reply).unwrap()).unwrap(), reply);
}

#[test]
fn pair_success_adulterado_e_recusado() {
    let identity = key("identity_private");
    let random = arr("device_sig_random");
    let container = v("device_identity_container");

    let mut wrong_secret = arr::<32>("adv_secret");
    wrong_secret[0] ^= 1;
    assert_eq!(
        verify_pair_success(&container, &wrong_secret, &identity, &random),
        Err(PairError::HmacMismatch)
    );

    // Bit alterado dentro dos detalhes: o HMAC deixa de conferir.
    let mut tampered = container.clone();
    tampered[20] ^= 1;
    assert_eq!(
        verify_pair_success(&tampered, &arr("adv_secret"), &identity, &random),
        Err(PairError::HmacMismatch)
    );

    // Outro dispositivo (outra identidade) não pode usar a assinatura da conta.
    let other = KeyPair::from_secret_bytes([9; 32]);
    assert_eq!(
        verify_pair_success(&container, &arr("adv_secret"), &other, &random),
        Err(PairError::SignatureMismatch)
    );
    assert_eq!(
        verify_pair_success(&[0xFF], &arr("adv_secret"), &identity, &random),
        Err(PairError::Malformed)
    );
    assert_eq!(PairError::HmacMismatch.reply(), (401, "hmac-mismatch"));
    let err = pair_error("abc.1", PairError::SignatureMismatch);
    assert_eq!(decode_node(&encode_node(&err).unwrap()).unwrap(), err);
}

#[test]
fn refs_do_pair_device_e_confirmacao() {
    let refs = ["2@primeiro", "2@segundo"].map(|r| Node {
        tag: "ref".into(),
        attrs: vec![],
        content: Content::Bytes(r.as_bytes().to_vec()),
    });
    let mut children = refs.to_vec();
    children.push(Node {
        tag: "outro".into(),
        attrs: vec![],
        content: Content::None,
    });
    let pair_device = Node {
        tag: "pair-device".into(),
        attrs: vec![],
        content: Content::Nodes(children),
    };
    assert_eq!(pair_device_refs(&pair_device), ["2@primeiro", "2@segundo"]);

    let ack = pair_device_ack("x1");
    assert_eq!(ack.attr("type"), Some(&AttrValue::Text("result".into())));
    assert_eq!(ack.attr("id"), Some(&AttrValue::Text("x1".into())));
}

#[test]
fn jids_da_conta_vem_do_pair_success_e_ficam_gravados() {
    use ferrux::Jid;
    use ferrux::auth::pair_success_jids;
    use ferrux::device::{Device, DeviceState};
    use ferrux::store::EncryptedStore;

    let pn = Jid::Device {
        user: "5511900000002".into(),
        domain_type: 0,
        device: 7,
    };
    let lid = Jid::Device {
        user: "930".into(),
        domain_type: 1,
        device: 7,
    };
    let device_node = Node {
        tag: "device".into(),
        attrs: vec![
            ("jid".into(), AttrValue::Jid(pn.clone())),
            ("lid".into(), AttrValue::Jid(lid.clone())),
        ],
        content: Content::None,
    };
    let success = Node {
        tag: "pair-success".into(),
        attrs: vec![],
        content: Content::Nodes(vec![device_node]),
    };
    let (jid, own_lid) = pair_success_jids(&success).unwrap();
    assert_eq!((&jid, own_lid.as_ref()), (&pn, Some(&lid)));
    assert!(
        pair_success_jids(&Node {
            tag: "pair-success".into(),
            attrs: vec![],
            content: Content::None
        })
        .is_none()
    );

    let dir = std::env::temp_dir().join(format!("ferrux-conta-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let open = || {
        Device::open(EncryptedStore::new(dir.join("d.bin"), &[5; 32]), || {
            DeviceState::new(5, KeyPair::generate(), KeyPair::generate(), &[5; 64])
        })
        .unwrap()
    };
    open().set_own_jid(&jid, own_lid.as_ref()).unwrap();
    let reopened = open();
    let own_pn = Jid::Pair {
        user: Some("5511900000002".into()),
        server: "s.whatsapp.net".into(),
    };
    assert_eq!(
        reopened.state().lid_for_pn(&own_pn),
        Some(Jid::Pair {
            user: Some("930".into()),
            server: "lid".into()
        }),
        "par da própria conta gravado"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
