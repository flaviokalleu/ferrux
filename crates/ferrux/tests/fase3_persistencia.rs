//! Arquivo de estado cifrado e gravado de forma atômica.

use ferrux::store::{EncryptedStore, StoreError};

fn dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ferrux-store-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn grava_cifrado_e_le_de_volta() {
    let dir = dir();
    let store = EncryptedStore::new(dir.join("cliente-a.bin"), &[7; 32]);
    assert!(store.load().unwrap().is_none());
    store.save(b"estado secreto v1").unwrap();
    let raw = std::fs::read(store.path()).unwrap();
    assert!(
        !raw.windows(7).any(|w| w == b"secreto"),
        "conteúdo gravado em claro"
    );
    assert_eq!(&**store.load().unwrap().unwrap(), b"estado secreto v1");
    store.save(b"estado v2").unwrap();
    assert_eq!(&**store.load().unwrap().unwrap(), b"estado v2");
    // Nonce novo a cada gravação: o mesmo conteúdo gera bytes diferentes.
    store.save(b"estado v2").unwrap();
    assert_ne!(std::fs::read(store.path()).unwrap(), raw);
    // Nenhum temporário fica para trás.
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    assert!(!format!("{store:?}").contains("7, 7"));
}

#[test]
fn chave_errada_ou_adulteracao_nao_devolvem_nada() {
    let dir = dir();
    let path = dir.join("cliente-b.bin");
    EncryptedStore::new(&path, &[1; 32])
        .save(b"conteudo")
        .unwrap();
    assert!(matches!(
        EncryptedStore::new(&path, &[2; 32]).load(),
        Err(StoreError::Authentication)
    ));

    let mut raw = std::fs::read(&path).unwrap();
    let last = raw.len() - 1;
    raw[last] ^= 1;
    std::fs::write(&path, &raw).unwrap();
    assert!(matches!(
        EncryptedStore::new(&path, &[1; 32]).load(),
        Err(StoreError::Authentication)
    ));

    std::fs::write(&path, b"FRXS\x02 qualquer coisa com tamanho suficiente").unwrap();
    assert!(matches!(
        EncryptedStore::new(&path, &[1; 32]).load(),
        Err(StoreError::InvalidFormat)
    ));
    std::fs::write(&path, b"curto").unwrap();
    assert!(matches!(
        EncryptedStore::new(&path, &[1; 32]).load(),
        Err(StoreError::InvalidFormat)
    ));
}

#[test]
fn falha_na_gravacao_preserva_o_arquivo_anterior() {
    let dir = dir();
    let path = dir.join("cliente-c.bin");
    let store = EncryptedStore::new(&path, &[3; 32]);
    store.save(b"versao boa").unwrap();
    // Um diretório ocupando o nome do temporário força a falha antes do rename.
    let tmp = dir.join(format!(".cliente-c.bin.tmp-{}", std::process::id()));
    std::fs::create_dir(&tmp).unwrap();
    assert!(matches!(store.save(b"versao nova"), Err(StoreError::Io(_))));
    std::fs::remove_dir(&tmp).unwrap();
    assert_eq!(&**store.load().unwrap().unwrap(), b"versao boa");
}

#[test]
fn clientes_isolados_em_arquivos_e_chaves_proprias() {
    let dir = dir();
    let a = EncryptedStore::new(dir.join("a.bin"), &[4; 32]);
    let b = EncryptedStore::new(dir.join("b.bin"), &[5; 32]);
    a.save(b"de a").unwrap();
    b.save(b"de b").unwrap();
    assert_eq!(&**a.load().unwrap().unwrap(), b"de a");
    assert_eq!(&**b.load().unwrap().unwrap(), b"de b");
    assert!(matches!(
        EncryptedStore::new(dir.join("a.bin"), &[5; 32]).load(),
        Err(StoreError::Authentication)
    ));
}
