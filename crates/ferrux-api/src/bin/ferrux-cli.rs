//! Linha de comando para a API REST do Ferrux. Lê `FERRUX_API_URL` (padrão
//! `http://127.0.0.1:8080`) e `FERRUX_API_KEY`; a chave nunca vai em
//! argumento, para não aparecer na lista de processos. Imprime o JSON da
//! resposta; sai com 0 em 2xx, 1 em erro da API e 2 em uso ou conexão.

use std::process::ExitCode;
use std::time::Duration;

use axum::body::Bytes;
use axum::http::{Method, Request};
use ferrux_api::IDEMPOTENCY_HEADER;
use ferrux_api::webhook::client;
use http_body_util::{BodyExt, Full, Limited};

const USAGE: &str = "uso: ferrux-cli <comando>
  send <para> <texto> [--idempotency-key <chave>]
  list [--cursor <cursor>] [--limit <n>]
  get <id>
  audit
  failures
variáveis: FERRUX_API_URL, FERRUX_API_KEY";

/// Resposta maior que isso é recusada.
const MAX_RESPONSE: usize = 4 << 20;
const TIMEOUT: Duration = Duration::from_secs(30);

struct Call {
    method: Method,
    path: String,
    body: Option<serde_json::Value>,
    idempotency_key: Option<String>,
}

fn flag(args: &mut Vec<String>, name: &str) -> Result<Option<String>, String> {
    let Some(at) = args.iter().position(|a| a == name) else {
        return Ok(None);
    };
    if at + 1 >= args.len() {
        return Err(format!("{name} precisa de um valor"));
    }
    let value = args.remove(at + 1);
    args.remove(at);
    Ok(Some(value))
}

/// Codifica um valor de query (RFC 3986, só não reservados ficam).
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn parse(mut args: Vec<String>) -> Result<Call, String> {
    let idempotency_key = flag(&mut args, "--idempotency-key")?;
    let cursor = flag(&mut args, "--cursor")?;
    let limit = flag(&mut args, "--limit")?;
    let call = |method, path: String, body| Call {
        method,
        path,
        body,
        idempotency_key: None,
    };
    let parsed = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["send", to, text] => Call {
            idempotency_key,
            ..call(
                Method::POST,
                "/v1/messages".into(),
                Some(serde_json::json!({ "to": to, "text": text })),
            )
        },
        ["list"] => {
            let query: Vec<String> = [("cursor", cursor), ("limit", limit)]
                .into_iter()
                .filter_map(|(k, v)| Some(format!("{k}={}", encode(&v?))))
                .collect();
            let path = if query.is_empty() {
                "/v1/messages".into()
            } else {
                format!("/v1/messages?{}", query.join("&"))
            };
            call(Method::GET, path, None)
        }
        ["get", id] => call(Method::GET, format!("/v1/messages/{}", encode(id)), None),
        ["audit"] => call(Method::GET, "/v1/audit".into(), None),
        ["failures"] => call(Method::GET, "/v1/webhooks/failures".into(), None),
        _ => return Err(USAGE.into()),
    };
    Ok(parsed)
}

async fn run(call: Call) -> Result<(u16, String), String> {
    let base = std::env::var("FERRUX_API_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".into());
    let key = std::env::var("FERRUX_API_KEY").map_err(|_| "defina FERRUX_API_KEY".to_owned())?;
    let mut request = Request::builder()
        .method(call.method)
        .uri(format!("{}{}", base.trim_end_matches('/'), call.path))
        .header("authorization", format!("Bearer {key}"));
    if let Some(idempotency) = &call.idempotency_key {
        request = request.header(IDEMPOTENCY_HEADER, idempotency);
    }
    let body = match &call.body {
        Some(json) => {
            request = request.header("content-type", "application/json");
            Bytes::from(json.to_string())
        }
        None => Bytes::new(),
    };
    let request = request
        .body(Full::new(body))
        .map_err(|e| format!("pedido inválido: {e}"))?;
    let response = tokio::time::timeout(TIMEOUT, client().request(request))
        .await
        .map_err(|_| "tempo esgotado".to_owned())?
        .map_err(|e| format!("falha de conexão: {e}"))?;
    let status = response.status().as_u16();
    let bytes = Limited::new(response.into_body(), MAX_RESPONSE)
        .collect()
        .await
        .map_err(|e| format!("resposta inválida: {e}"))?
        .to_bytes();
    Ok((status, String::from_utf8_lossy(&bytes).into_owned()))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let call = match parse(std::env::args().skip(1).collect()) {
        Ok(call) => call,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    match run(call).await {
        Ok((status, body)) => {
            println!("{body}");
            if (200..300).contains(&status) {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(message) => {
            eprintln!("ferrux-cli: {message}");
            ExitCode::from(2)
        }
    }
}
