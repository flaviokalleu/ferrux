//! `/metrics`: formato Prometheus, escopo próprio e rótulos de cardinalidade
//! fixa, sem caminho, id, cliente ou método arbitrário.

use std::sync::Arc;

use axum::body::Body;
use axum::http::Request;
use ferrux_api::config::{ApiKey, Config, Scope};
use ferrux_api::router;
use ferrux_api::state::AppState;
use tower::ServiceExt;

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    key: &str,
    body: Option<&str>,
) -> (u16, String) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {key}"))
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_owned())))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

#[tokio::test]
async fn metricas_contam_sem_vazar_dados() {
    let config = Config {
        keys: vec![
            ApiKey::from_secret(
                "chave-a",
                "cliente-secreto",
                &[Scope::MessagesWrite, Scope::MessagesRead, Scope::Audit],
            ),
            ApiKey::from_secret("operador", "operacao", &[Scope::Metrics]),
        ],
        rate_per_minute: 1000,
        quota_messages: 10,
        webhook: None,
    };
    let app = router(Arc::new(AppState::new(config)));
    let body = r#"{"to":"5511900000001","text":"conteudo-privado"}"#;
    assert_eq!(
        call(&app, "POST", "/v1/messages", "chave-a", Some(body))
            .await
            .0,
        201
    );
    assert_eq!(
        call(&app, "GET", "/v1/messages/msg_idsecreto", "chave-a", None)
            .await
            .0,
        404
    );
    assert_eq!(
        call(&app, "GET", "/caminho/secreto/123", "chave-a", None)
            .await
            .0,
        404
    );
    call(&app, "FOOBAR", "/v1/messages", "chave-a", None).await;

    assert_eq!(
        call(&app, "GET", "/metrics", "chave-a", None).await.0,
        403,
        "auditoria não basta"
    );
    let (status, text) = call(&app, "GET", "/metrics", "operador", None).await;
    assert_eq!(status, 200);
    for expected in [
        r#"ferrux_api_requests_total{method="POST",route="/v1/messages",status="201"} 1"#,
        r#"ferrux_api_requests_total{method="GET",route="/v1/messages/{id}",status="404"} 1"#,
        r#"ferrux_api_requests_total{method="GET",route="unmatched",status="404"} 1"#,
        r#"ferrux_api_requests_total{method="GET",route="/metrics",status="403"} 1"#,
        "# TYPE ferrux_api_requests_total counter",
        "ferrux_api_ws_subscribers 0",
        "# TYPE ferrux_api_request_seconds histogram",
        r#"ferrux_api_request_seconds_bucket{method="POST",route="/v1/messages",status="201",le="+Inf"} 1"#,
        r#"ferrux_api_request_seconds_count{method="POST",route="/v1/messages",status="201"} 1"#,
    ] {
        assert!(text.contains(expected), "falta {expected}:\n{text}");
    }
    assert!(text.contains(r#"method="OTHER""#), "{text}");
    // Baldes acumulados: nunca diminuem e o último é o total.
    let post: Vec<u64> = text
        .lines()
        .filter(|l| l.starts_with(r#"ferrux_api_request_seconds_bucket{method="POST""#))
        .map(|l| l.rsplit(' ').next().unwrap().parse().unwrap())
        .collect();
    assert_eq!(post.len(), 12);
    assert!(
        post.windows(2).all(|w| w[0] <= w[1]) && post[11] == 1,
        "{post:?}"
    );
    for leaked in [
        "idsecreto",
        "caminho",
        "cliente-secreto",
        "conteudo-privado",
        "5511900000001",
        "FOOBAR",
    ] {
        assert!(!text.contains(leaked), "vazou {leaked}:\n{text}");
    }
}
