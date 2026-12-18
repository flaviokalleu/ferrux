//! CLI (`ferrux-cli`) contra a API num servidor real: envio, idempotência,
//! leitura, paginação, isolamento entre clientes e códigos de saída.

use std::process::Command;
use std::sync::Arc;

use ferrux_api::config::{ApiKey, Config, Scope};
use ferrux_api::router;
use ferrux_api::state::AppState;
use serde_json::Value;

const ALL: &[Scope] = &[Scope::MessagesWrite, Scope::MessagesRead, Scope::Audit];

async fn serve() -> String {
    let config = Config {
        keys: vec![
            ApiKey::from_secret("chave-a", "cliente-a", ALL),
            ApiKey::from_secret("chave-b", "cliente-b", ALL),
        ],
        rate_per_minute: 1000,
        quota_messages: 100,
        webhook: None,
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = router(Arc::new(AppState::new(config)));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

/// Roda a CLI; devolve (código de saída, JSON da saída padrão).
async fn cli(url: &str, key: Option<&str>, args: &[&str]) -> (i32, Value) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ferrux-cli"));
    command
        .args(args)
        .env("FERRUX_API_URL", url)
        .env_remove("FERRUX_API_KEY");
    if let Some(key) = key {
        command.env("FERRUX_API_KEY", key);
    }
    let output = tokio::task::spawn_blocking(move || command.output().unwrap())
        .await
        .unwrap();
    let json = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
    (output.status.code().unwrap(), json)
}

#[tokio::test(flavor = "multi_thread")]
async fn cli_envia_le_e_respeita_clientes() {
    let url = serve().await;
    assert_eq!(cli(&url, None, &["list"]).await.0, 2, "sem chave");
    assert_eq!(
        cli(&url, Some("chave-a"), &["desconhecido"]).await.0,
        2,
        "uso"
    );
    assert_eq!(
        cli(
            &url,
            Some("chave-a"),
            &["send", "5511900000001", "oi", "--idempotency-key"]
        )
        .await
        .0,
        2
    );
    assert_eq!(cli(&url, Some("errada"), &["list"]).await.0, 1, "401");

    let (code, sent) = cli(
        &url,
        Some("chave-a"),
        &["send", "5511900000001", "oi", "--idempotency-key", "k1"],
    )
    .await;
    assert_eq!(code, 0, "{sent}");
    let id = sent["id"].as_str().unwrap().to_owned();
    let (code, again) = cli(
        &url,
        Some("chave-a"),
        &["send", "5511900000001", "oi", "--idempotency-key", "k1"],
    )
    .await;
    assert_eq!(
        (code, again["id"].as_str()),
        (0, Some(id.as_str())),
        "mesma chave, mesma mensagem"
    );
    cli(&url, Some("chave-a"), &["send", "5511900000001", "outra"]).await;

    let (code, got) = cli(&url, Some("chave-a"), &["get", &id]).await;
    assert_eq!((code, got["text"].as_str()), (0, Some("oi")));
    assert_eq!(
        cli(&url, Some("chave-b"), &["get", &id]).await.0,
        1,
        "B não lê a mensagem de A"
    );
    assert_eq!(
        cli(&url, Some("chave-a"), &["get", "../audit"]).await.0,
        1,
        "id vai codificado"
    );

    let (code, page) = cli(&url, Some("chave-a"), &["list", "--limit", "1"]).await;
    assert_eq!(code, 0, "{page}");
    assert_eq!(page["data"].as_array().unwrap().len(), 1);
    let cursor = page["next_cursor"].as_str().unwrap().to_owned();
    let (code, rest) = cli(
        &url,
        Some("chave-a"),
        &["list", "--limit", "1", "--cursor", &cursor],
    )
    .await;
    assert_eq!(code, 0);
    let ids = [&page["data"][0]["id"], &rest["data"][0]["id"]];
    assert_ne!(ids[0], ids[1], "a segunda página traz a outra mensagem");
    let (_, audit) = cli(&url, Some("chave-a"), &["audit"]).await;
    assert!(audit.to_string().contains("message.queued"));
    let (_, empty) = cli(&url, Some("chave-b"), &["list"]).await;
    assert!(
        !empty.to_string().contains("msg_"),
        "B não lista mensagens de A: {empty}"
    );

    assert_eq!(
        cli("http://127.0.0.1:1", Some("chave-a"), &["list"])
            .await
            .0,
        2,
        "sem conexão"
    );
}
