//! Aceite da fase 7: acesso entre clientes, repetição da mesma operação,
//! assinatura inválida, destinatário do webhook indisponível, limites e erros.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Request, StatusCode};
use ferrux_api::config::{ApiKey, Config, Scope, WebhookConfig};
use ferrux_api::state::AppState;
use ferrux_api::webhook::{
    EVENT_ID_HEADER, SIGNATURE_HEADER, SignatureError, TIMESTAMP_HEADER, Verifier,
};
use ferrux_api::{IDEMPOTENCY_HEADER, router};
use serde_json::{Value, json};
use tower::ServiceExt;

const ALL: &[Scope] = &[Scope::MessagesWrite, Scope::MessagesRead, Scope::Audit];

fn config(webhook: Option<WebhookConfig>) -> Config {
    Config {
        keys: vec![
            ApiKey::from_secret("chave-a", "cliente-a", ALL),
            ApiKey::from_secret("chave-b", "cliente-b", ALL),
            ApiKey::from_secret("chave-leitura", "cliente-a", &[Scope::MessagesRead]),
        ],
        rate_per_minute: 1000,
        quota_messages: 3,
        webhook,
    }
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    key: Option<&str>,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Value) {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(key) = key {
        request = request.header("authorization", format!("Bearer {key}"));
    }
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = match body {
        Some(body) => request
            .header("content-type", "application/json")
            .body(Body::from(body.to_string())),
        None => request.body(Body::empty()),
    }
    .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn send_body(text: &str) -> Option<Value> {
    Some(json!({ "to": "5511900000001", "text": text }))
}

#[tokio::test]
async fn clientes_nao_veem_dados_uns_dos_outros_e_escopos_valem() {
    let app = router(Arc::new(AppState::new(config(None))));
    let (status, _, created) = call(
        &app,
        "POST",
        "/v1/messages",
        Some("chave-a"),
        &[],
        send_body("oi"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = created["id"].as_str().unwrap();

    let (status, _, body) = call(
        &app,
        "GET",
        &format!("/v1/messages/{id}"),
        Some("chave-b"),
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "not_found");
    let (_, _, page) = call(&app, "GET", "/v1/messages", Some("chave-b"), &[], None).await;
    assert_eq!(page["data"], json!([]));
    let (_, _, audit) = call(&app, "GET", "/v1/audit", Some("chave-b"), &[], None).await;
    assert_eq!(audit, json!([]));

    let (status, _, own) = call(
        &app,
        "GET",
        &format!("/v1/messages/{id}"),
        Some("chave-leitura"),
        &[],
        None,
    )
    .await;
    assert_eq!((status, own["text"].as_str()), (StatusCode::OK, Some("oi")));
    let (status, _, body) = call(
        &app,
        "POST",
        "/v1/messages",
        Some("chave-leitura"),
        &[],
        send_body("x"),
    )
    .await;
    assert_eq!(
        (status, body["error"]["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("forbidden"))
    );
    let (status, _, _) = call(&app, "GET", "/v1/audit", Some("chave-leitura"), &[], None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    for key in [None, Some("chave-errada")] {
        let (status, headers, body) = call(&app, "GET", "/v1/messages", key, &[], None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(
            body["error"]["request_id"].as_str(),
            headers.get("x-request-id").and_then(|v| v.to_str().ok())
        );
    }
}

#[tokio::test]
async fn mesma_operacao_repetida_cria_uma_vez() {
    let app = router(Arc::new(AppState::new(config(None))));
    let key = [(IDEMPOTENCY_HEADER, "pedido-1")];
    let (s1, _, first) = call(
        &app,
        "POST",
        "/v1/messages",
        Some("chave-a"),
        &key,
        send_body("oi"),
    )
    .await;
    let (s2, _, second) = call(
        &app,
        "POST",
        "/v1/messages",
        Some("chave-a"),
        &key,
        send_body("oi"),
    )
    .await;
    assert_eq!((s1, s2), (StatusCode::CREATED, StatusCode::OK));
    assert_eq!(first, second);
    let (status, _, body) = call(
        &app,
        "POST",
        "/v1/messages",
        Some("chave-a"),
        &key,
        send_body("outro"),
    )
    .await;
    assert_eq!(
        (status, body["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("idempotency_conflict"))
    );
    // A mesma chave em outro cliente é independente.
    let (status, _, other) = call(
        &app,
        "POST",
        "/v1/messages",
        Some("chave-b"),
        &key,
        send_body("oi"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_ne!(other["id"], first["id"]);

    let (_, _, page) = call(&app, "GET", "/v1/messages", Some("chave-a"), &[], None).await;
    assert_eq!(page["data"].as_array().unwrap().len(), 1);
    let (_, _, audit) = call(
        &app,
        "GET",
        "/v1/audit",
        Some("chave-a"),
        &[("x-request-id", "req-42")],
        None,
    )
    .await;
    assert_eq!(audit.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn validacao_paginacao_cota_e_versao() {
    let app = router(Arc::new(AppState::new(config(None))));
    for body in [
        json!({ "to": "123", "text": "oi" }),
        json!({ "to": "5511900000001", "text": "" }),
        json!({ "to": "5511900000001", "text": "x".repeat(4097) }),
        json!({ "to": "5511900000001", "text": "oi", "extra": 1 }),
        json!({ "to": 5511900000001u64, "text": "oi" }),
    ] {
        let (status, _, error) = call(
            &app,
            "POST",
            "/v1/messages",
            Some("chave-a"),
            &[],
            Some(body),
        )
        .await;
        assert_eq!(
            (status, error["error"]["code"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid_request"))
        );
    }
    let (status, _, _) = call(
        &app,
        "POST",
        "/v1/messages",
        Some("chave-a"),
        &[(IDEMPOTENCY_HEADER, "")],
        send_body("oi"),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    for n in 0..3 {
        let (status, _, _) = call(
            &app,
            "POST",
            "/v1/messages",
            Some("chave-a"),
            &[],
            send_body(&n.to_string()),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
    }
    let (status, _, body) = call(
        &app,
        "POST",
        "/v1/messages",
        Some("chave-a"),
        &[],
        send_body("4"),
    )
    .await;
    assert_eq!(
        (status, body["error"]["code"].as_str()),
        (StatusCode::TOO_MANY_REQUESTS, Some("quota_exceeded"))
    );

    let (_, _, page) = call(
        &app,
        "GET",
        "/v1/messages?limit=2",
        Some("chave-a"),
        &[],
        None,
    )
    .await;
    assert_eq!(page["data"].as_array().unwrap().len(), 2);
    let cursor = page["next_cursor"].as_str().unwrap();
    let (_, _, page) = call(
        &app,
        "GET",
        &format!("/v1/messages?limit=2&cursor={cursor}"),
        Some("chave-a"),
        &[],
        None,
    )
    .await;
    assert_eq!(
        (page["data"].as_array().unwrap().len(), &page["next_cursor"]),
        (1, &Value::Null)
    );
    for bad in ["limit=0", "limit=101", "cursor=x", "limit=abc"] {
        let (status, _, _) = call(
            &app,
            "GET",
            &format!("/v1/messages?{bad}"),
            Some("chave-a"),
            &[],
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
    }
    let (status, _, _) = call(&app, "GET", "/v2/messages", Some("chave-a"), &[], None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, spec) = call(&app, "GET", "/v1/openapi.json", None, &[], None).await;
    assert_eq!(
        (status, spec["openapi"].as_str()),
        (StatusCode::OK, Some("3.1.0"))
    );
    // Toda rota do roteador está documentada.
    let routes = include_str!("../src/routes/mod.rs");
    let declared: Vec<&str> = routes
        .split(".route(")
        .skip(1)
        .filter_map(|r| r.trim_start().strip_prefix('"')?.split('"').next())
        .collect();
    assert!(declared.len() >= 7, "{declared:?}");
    for route in declared {
        assert!(spec["paths"].get(route).is_some(), "sem OpenAPI: {route}");
    }
}

#[tokio::test(start_paused = true)]
async fn limite_de_taxa_por_cliente() {
    let mut config = config(None);
    config.rate_per_minute = 2;
    let app = router(Arc::new(AppState::new(config)));
    for _ in 0..2 {
        assert_eq!(
            call(&app, "GET", "/v1/messages", Some("chave-a"), &[], None)
                .await
                .0,
            StatusCode::OK
        );
    }
    let (status, headers, _) = call(&app, "GET", "/v1/messages", Some("chave-a"), &[], None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(headers.get("retry-after").unwrap(), "30");
    assert_eq!(
        call(&app, "GET", "/v1/messages", Some("chave-b"), &[], None)
            .await
            .0,
        StatusCode::OK
    );
    tokio::time::advance(Duration::from_secs(30)).await;
    assert_eq!(
        call(&app, "GET", "/v1/messages", Some("chave-a"), &[], None)
            .await
            .0,
        StatusCode::OK
    );
}

/// Receptor local que responde com `status` e confere a assinatura.
async fn receiver(
    status: StatusCode,
    secret: &'static [u8],
) -> (String, Arc<Mutex<Vec<Result<(), SignatureError>>>>) {
    let results = Arc::new(Mutex::new(Vec::new()));
    let verifier = Arc::new(Mutex::new(Verifier::default()));
    let seen = results.clone();
    let app = axum::Router::new().route(
        "/hook",
        axum::routing::post(move |headers: HeaderMap, body: Bytes| {
            let seen = seen.clone();
            let verifier = verifier.clone();
            async move {
                let h = |name: &str| {
                    headers
                        .get(name)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_owned()
                };
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_secs();
                let result = verifier.lock().unwrap().verify(
                    secret,
                    &h(EVENT_ID_HEADER),
                    &h(TIMESTAMP_HEADER),
                    &h(SIGNATURE_HEADER),
                    &body,
                    now,
                );
                seen.lock().unwrap().push(result);
                status
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/hook", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, results)
}

fn webhook(url: String, secret: &[u8]) -> Option<WebhookConfig> {
    Some(WebhookConfig {
        url,
        secret: secret.to_vec(),
        max_attempts: 3,
        base_backoff: Duration::from_millis(10),
    })
}

async fn wait_for(state: &AppState, check: impl Fn(&AppState) -> bool) {
    for _ in 0..300 {
        if check(state) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("condição não atingida em 3 s");
}

#[tokio::test]
async fn webhook_assinado_entregue_uma_vez() {
    let (url, results) = receiver(StatusCode::OK, b"segredo").await;
    let state = Arc::new(AppState::new(config(webhook(url, b"segredo"))));
    let app = router(state.clone());
    call(
        &app,
        "POST",
        "/v1/messages",
        Some("chave-a"),
        &[],
        send_body("oi"),
    )
    .await;
    wait_for(&state, |_| !results.lock().unwrap().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(*results.lock().unwrap(), vec![Ok(())]);
    assert!(state.lock().dead_letters.is_empty());
}

#[tokio::test]
async fn assinatura_invalida_e_recusada_pelo_receptor() {
    let (url, results) = receiver(StatusCode::UNAUTHORIZED, b"segredo-do-receptor").await;
    let state = Arc::new(AppState::new(config(webhook(url, b"segredo-errado"))));
    let app = router(state.clone());
    call(
        &app,
        "POST",
        "/v1/messages",
        Some("chave-a"),
        &[],
        send_body("oi"),
    )
    .await;
    wait_for(&state, |s| !s.lock().dead_letters.is_empty()).await;
    assert_eq!(
        *results.lock().unwrap(),
        vec![Err(SignatureError::BadSignature); 3]
    );
    let (_, _, failures) = call(
        &app,
        "GET",
        "/v1/webhooks/failures",
        Some("chave-a"),
        &[],
        None,
    )
    .await;
    assert_eq!(failures[0]["attempts"], 3);
    assert_eq!(failures[0]["last_error"], "status 401");
    assert!(
        failures[0]["event"]["data"].get("text").is_none(),
        "o webhook não leva o texto"
    );
    let (_, _, other) = call(
        &app,
        "GET",
        "/v1/webhooks/failures",
        Some("chave-b"),
        &[],
        None,
    )
    .await;
    assert_eq!(other, json!([]));
}

#[tokio::test]
async fn destinatario_indisponivel_esgota_reenvios_e_fica_para_inspecao() {
    let (url, results) = receiver(StatusCode::SERVICE_UNAVAILABLE, b"s").await;
    let state = Arc::new(AppState::new(config(webhook(url, b"s"))));
    let app = router(state.clone());
    call(
        &app,
        "POST",
        "/v1/messages",
        Some("chave-a"),
        &[],
        send_body("oi"),
    )
    .await;
    wait_for(&state, |s| !s.lock().dead_letters.is_empty()).await;
    assert_eq!(
        results.lock().unwrap().len(),
        3,
        "exatamente max_attempts tentativas"
    );
    assert_eq!(state.lock().dead_letters[0].last_error, "status 503");

    // Porta fechada: falha de conexão também é limitada.
    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/hook", closed.local_addr().unwrap());
    drop(closed);
    let state = Arc::new(AppState::new(config(webhook(url, b"s"))));
    let app = router(state.clone());
    call(
        &app,
        "POST",
        "/v1/messages",
        Some("chave-a"),
        &[],
        send_body("oi"),
    )
    .await;
    wait_for(&state, |s| !s.lock().dead_letters.is_empty()).await;
    let dead = &state.lock().dead_letters[0];
    assert_eq!(dead.attempts, 3);
    assert!(
        dead.last_error.starts_with("falha de conexão"),
        "{}",
        dead.last_error
    );
}
