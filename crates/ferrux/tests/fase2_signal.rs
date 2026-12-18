//! Signal 1:1 e Sender Keys contra vetores de go.mau.fi/libsignal
//! (`fixtures/libsignal_go_signal.tsv`), com aleatoriedade registrada para
//! reproduzir as mensagens byte a byte.

use ferrux::KeyPair;
use ferrux::signal::{
    Encrypted, LocalIdentity, PreKeyBundle, SenderKeyDistribution, SenderKeyRecord, Session,
    SignalError, SignalMessage, parse_public, sign_prekey, verify_prekey,
};

const VECTORS: &str = include_str!("fixtures/libsignal_go_signal.tsv");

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

fn key(bytes: &[u8]) -> KeyPair {
    KeyPair::from_secret_bytes(bytes.try_into().unwrap())
}

fn public(name: &str) -> [u8; 32] {
    parse_public(&v(name)).unwrap()
}

/// Entrega as chaves sorteadas na ordem registrada pela libsignal.
fn draws(name: &str) -> impl FnMut() -> KeyPair {
    let bytes = v(name);
    let mut next = 0;
    move || {
        let k = key(&bytes[next..next + 32]);
        next += 32;
        k
    }
}

fn no_draw() -> KeyPair {
    panic!("nenhuma catraca nova era esperada")
}

fn alice() -> LocalIdentity {
    LocalIdentity {
        identity: key(&v("alice_identity_private")),
        registration_id: 1111,
    }
}

fn bob() -> LocalIdentity {
    LocalIdentity {
        identity: key(&v("bob_identity_private")),
        registration_id: 2222,
    }
}

fn bundle() -> PreKeyBundle {
    PreKeyBundle {
        registration_id: 2222,
        identity_key: public("bob_identity_public"),
        signed_pre_key_id: 7,
        signed_pre_key: *key(&v("bob_spk_private")).public(),
        signed_pre_key_signature: arr("bob_spk_signature"),
        pre_key: Some((31, *key(&v("bob_opk_private")).public())),
    }
}

fn alice_session() -> Session {
    let mut next = draws("alice_process_bundle_random");
    let mut session = Session::default();
    session
        .initiate(&alice(), &bundle(), next(), next())
        .unwrap();
    session
}

fn bob_receive_first(
    session: &mut Session,
    bytes: &[u8],
) -> Result<ferrux::signal::Decrypted, SignalError> {
    session.decrypt_prekey_message(
        bytes,
        &bob(),
        |id| (id == 7).then(|| key(&v("bob_spk_private"))),
        |id| (id == 31).then(|| key(&v("bob_opk_private"))),
        |_| true,
        &mut draws("bob_dec_1_random"),
    )
}

#[test]
fn assinatura_xeddsa_igual_a_libsignal() {
    let identity = key(&v("bob_identity_private"));
    let spk = public("bob_spk_public");
    assert_eq!(identity.public(), &public("bob_identity_public"));
    assert_eq!(
        sign_prekey(&identity, &spk, &arr("bob_spk_sig_random")),
        arr::<64>("bob_spk_signature")
    );
    assert!(verify_prekey(
        identity.public(),
        &spk,
        &arr("bob_spk_signature")
    ));
    let mut bad = arr::<64>("bob_spk_signature");
    bad[5] ^= 1;
    assert!(!verify_prekey(identity.public(), &spk, &bad));
}

#[test]
fn alice_reproduz_as_mensagens_da_libsignal() {
    let mut session = alice_session();
    for n in 1..=2 {
        let out = session.encrypt(&v(&format!("a2b_{n}_plain"))).unwrap();
        assert!(matches!(out, Encrypted::PreKey(_)));
        assert_eq!(out.enc_type(), "pkmsg");
        assert_eq!(out.bytes(), v(&format!("a2b_{n}")), "a2b_{n}");
    }
    let reply = session
        .decrypt_message(&v("b2a_1"), &mut draws("alice_dec_1_random"))
        .unwrap();
    assert_eq!(reply, v("b2a_1_plain"));
    for n in 3..=5 {
        let out = session.encrypt(&v(&format!("a2b_{n}_plain"))).unwrap();
        assert_eq!(
            out.enc_type(),
            "msg",
            "depois da resposta não há mais pkmsg"
        );
        assert_eq!(out.bytes(), v(&format!("a2b_{n}")), "a2b_{n}");
    }
}

#[test]
fn bob_decifra_responde_e_trata_fora_de_ordem() {
    let mut session = Session::default();
    let first = bob_receive_first(&mut session, &v("a2b_1")).unwrap();
    assert_eq!(first.plaintext, v("a2b_1_plain"));
    assert_eq!(first.used_pre_key, Some(31));
    // Mesma chave base: reaproveita o estado e não consome prekey de novo.
    let second = session
        .decrypt_prekey_message(
            &v("a2b_2"),
            &bob(),
            |_| None,
            |_| None,
            |_| true,
            &mut no_draw,
        )
        .unwrap();
    assert_eq!(
        (second.plaintext, second.used_pre_key),
        (v("a2b_2_plain"), None)
    );

    // A resposta difere da libsignal em Go só no previousCounter (0 aqui,
    // u32::MAX lá por estouro) e, portanto, no MAC.
    let reply = session.encrypt(&v("b2a_1_plain")).unwrap();
    assert_eq!(reply.enc_type(), "msg");
    let ours = SignalMessage::parse(reply.bytes()).unwrap();
    let theirs = SignalMessage::parse(&v("b2a_1")).unwrap();
    assert_eq!(
        (ours.ratchet_key, ours.counter, &ours.ciphertext),
        (theirs.ratchet_key, theirs.counter, &theirs.ciphertext)
    );
    assert_eq!(
        (ours.previous_counter, theirs.previous_counter),
        (0, u32::MAX)
    );

    let mut ratchet = draws("bob_dec_5_random");
    assert_eq!(
        session.decrypt_message(&v("a2b_5"), &mut ratchet).unwrap(),
        v("a2b_5_plain")
    );
    assert_eq!(
        session.decrypt_message(&v("a2b_3"), &mut no_draw).unwrap(),
        v("a2b_3_plain")
    );
    assert_eq!(
        session.decrypt_message(&v("a2b_4"), &mut no_draw).unwrap(),
        v("a2b_4_plain")
    );
    assert_eq!(
        session.decrypt_message(&v("a2b_3"), &mut no_draw),
        Err(SignalError::Duplicate)
    );
}

#[test]
fn falhas_nao_alteram_a_sessao() {
    let mut session = Session::default();
    bob_receive_first(&mut session, &v("a2b_1")).unwrap();
    let before = format!("{session:?}");

    let mut tampered = v("a2b_3");
    // Último byte da cifra, logo antes do MAC de 8 bytes.
    let last_cipher = tampered.len() - 9;
    tampered[last_cipher] ^= 1;
    let mut ratchet = draws("bob_dec_5_random");
    assert_eq!(
        session.decrypt_message(&tampered, &mut ratchet),
        Err(SignalError::BadMac)
    );
    let mut bad_mac = v("a2b_3");
    *bad_mac.last_mut().unwrap() ^= 1;
    assert_eq!(
        session.decrypt_message(&bad_mac, &mut draws("bob_dec_5_random")),
        Err(SignalError::BadMac)
    );
    let mut downgrade = v("a2b_3");
    downgrade[0] = 0x22;
    assert_eq!(
        session.decrypt_message(&downgrade, &mut no_draw),
        Err(SignalError::UnsupportedVersion { version: 2 })
    );
    assert_eq!(
        session.decrypt_message(&[0x33, 1, 2], &mut no_draw),
        Err(SignalError::Malformed)
    );
    assert_eq!(format!("{session:?}"), before);

    // A mensagem intacta continua decifrável: nenhuma chave foi consumida.
    assert_eq!(
        session
            .decrypt_message(&v("a2b_3"), &mut draws("bob_dec_5_random"))
            .unwrap(),
        v("a2b_3_plain")
    );
}

#[test]
fn x3dh_recusa_identidade_prekey_e_assinatura_invalidas() {
    let mut session = Session::default();
    let untrusted = session.decrypt_prekey_message(
        &v("a2b_1"),
        &bob(),
        |_| Some(key(&v("bob_spk_private"))),
        |_| Some(key(&v("bob_opk_private"))),
        |_| false,
        &mut no_draw,
    );
    assert_eq!(untrusted.unwrap_err(), SignalError::UntrustedIdentity);
    let missing = session.decrypt_prekey_message(
        &v("a2b_1"),
        &bob(),
        |_| Some(key(&v("bob_spk_private"))),
        |_| None,
        |_| true,
        &mut no_draw,
    );
    assert_eq!(missing.unwrap_err(), SignalError::MissingPreKey);
    assert!(!session.has_session());

    let mut bad = bundle();
    bad.signed_pre_key_signature[0] ^= 1;
    let mut next = draws("alice_process_bundle_random");
    assert_eq!(
        session.initiate(&alice(), &bad, next(), next()),
        Err(SignalError::BadSignature)
    );
    assert!(!session.has_session());
    assert_eq!(session.encrypt(b"x"), Err(SignalError::NoSession));
}

#[test]
fn salto_alem_do_limite_e_recusado() {
    let mut sender = alice_session();
    let mut receiver = Session::default();
    bob_receive_first(&mut receiver, sender.encrypt(b"primeira").unwrap().bytes()).unwrap();
    let mut last = Vec::new();
    for _ in 0..=ferrux::signal::MAX_FORWARD_JUMP + 1 {
        last = sender.encrypt(b"x").unwrap().bytes().to_vec();
    }
    let result =
        receiver.decrypt_prekey_message(&last, &bob(), |_| None, |_| None, |_| true, &mut no_draw);
    assert_eq!(result.unwrap_err(), SignalError::TooFarAhead);
}

#[test]
fn sender_key_igual_a_libsignal() {
    let skdm = SenderKeyDistribution::parse(&v("group_skdm")).unwrap();
    assert_eq!(skdm.encode(), v("group_skdm"));
    let signing = key(&v("group_signing_private"));
    assert_eq!(signing.public(), &skdm.signing_key);

    let mut own = SenderKeyRecord::create_own(skdm.key_id, skdm.chain_key, signing);
    assert_eq!(own.distribution(), Some(skdm.clone()));
    for n in 1..=3 {
        let out = own.encrypt(
            &v(&format!("group_msg_{n}_plain")),
            &arr(&format!("group_msg_{n}_sig_random")),
        );
        assert_eq!(out.unwrap(), v(&format!("group_msg_{n}")), "group_msg_{n}");
    }

    let mut member = SenderKeyRecord::default();
    assert_eq!(
        member.decrypt(&v("group_msg_1")),
        Err(SignalError::NoSession)
    );
    member.process(&skdm);
    let mut forged = v("group_msg_3");
    // Último byte da cifra, logo antes da assinatura de 64 bytes.
    let last_cipher = forged.len() - 65;
    forged[last_cipher] ^= 1;
    assert_eq!(member.decrypt(&forged), Err(SignalError::BadSignature));
    for n in [3, 1, 2] {
        assert_eq!(
            member.decrypt(&v(&format!("group_msg_{n}"))).unwrap(),
            v(&format!("group_msg_{n}_plain"))
        );
    }
    assert_eq!(
        member.decrypt(&v("group_msg_2")),
        Err(SignalError::Duplicate)
    );
}

#[test]
fn debug_nao_expoe_chaves_nem_conteudo() {
    let mut session = alice_session();
    let out = session.encrypt(b"segredo").unwrap();
    let skdm = SenderKeyDistribution::parse(&v("group_skdm")).unwrap();
    let text = format!("{session:?} {out:?} {:?} {skdm:?} {:?}", bundle(), alice());
    assert!(!text.contains("segredo"));
    for secret in [
        "bob_spk_private",
        "alice_identity_private",
        "group_signing_private",
    ] {
        let hex: String = v(secret).iter().map(|b| format!("{b:02x}")).collect();
        assert!(!text.contains(&hex[..16]));
    }
    assert!(!text.contains(&format!("{:?}", skdm.chain_key)));
}

/// Fase 3: estado salvo no meio da conversa e restaurado continua igual.
#[test]
fn sessao_e_sender_key_sobrevivem_a_serializacao() {
    let mut session = Session::default();
    bob_receive_first(&mut session, &v("a2b_1")).unwrap();
    let mut ratchet = draws("bob_dec_5_random");
    session.decrypt_message(&v("a2b_5"), &mut ratchet).unwrap();
    // Há chaves puladas (3 e 4) guardadas neste ponto.
    let mut restored = Session::from_bytes(&session.to_bytes()).unwrap();
    assert_eq!(restored.to_bytes(), session.to_bytes());
    assert_eq!(
        restored.decrypt_message(&v("a2b_3"), &mut no_draw).unwrap(),
        v("a2b_3_plain")
    );
    assert_eq!(
        restored.decrypt_message(&v("a2b_4"), &mut no_draw).unwrap(),
        v("a2b_4_plain")
    );
    assert_eq!(
        restored.encrypt(b"x").unwrap(),
        session.encrypt(b"x").unwrap()
    );

    let skdm = SenderKeyDistribution::parse(&v("group_skdm")).unwrap();
    let mut own = SenderKeyRecord::create_own(
        skdm.key_id,
        skdm.chain_key,
        key(&v("group_signing_private")),
    );
    own.encrypt(&v("group_msg_1_plain"), &arr("group_msg_1_sig_random"))
        .unwrap();
    let mut own = SenderKeyRecord::from_bytes(&own.to_bytes()).unwrap();
    assert_eq!(
        own.encrypt(&v("group_msg_2_plain"), &arr("group_msg_2_sig_random"))
            .unwrap(),
        v("group_msg_2")
    );

    let mut member = SenderKeyRecord::default();
    member.process(&skdm);
    member.decrypt(&v("group_msg_3")).unwrap();
    let mut member = SenderKeyRecord::from_bytes(&member.to_bytes()).unwrap();
    assert_eq!(
        member.decrypt(&v("group_msg_1")).unwrap(),
        v("group_msg_1_plain")
    );

    // Bytes inválidos não produzem estado parcial.
    let bytes = session.to_bytes();
    for cut in [1, bytes.len() / 2, bytes.len() - 1] {
        assert!(
            Session::from_bytes(&bytes[..cut]).is_err(),
            "corte em {cut}"
        );
    }
    assert_eq!(
        Session::from_bytes(&[0x08, 0x02]).unwrap_err(),
        SignalError::Malformed
    );
    assert_eq!(
        SenderKeyRecord::from_bytes(&[0x08, 0x09]).unwrap_err(),
        SignalError::Malformed
    );
}
