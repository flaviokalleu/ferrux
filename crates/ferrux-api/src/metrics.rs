//! Métricas Prometheus e log estruturado por requisição. Os rótulos usam o
//! modelo da rota (`/v1/messages/{id}`), nunca o caminho, o cliente ou o
//! conteúdo: cardinalidade fixa e nada privado.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Mutex;
use std::time::Instant;

use axum::extract::{MatchedPath, Request};
use axum::middleware::Next;
use axum::response::Response;

/// Modelo da rota que atendeu, levado da camada de rota para a externa.
#[derive(Clone)]
struct Route(String);

/// Limites dos baldes do histograma de latência, em segundos (os padrões do Prometheus).
const BUCKETS: [f64; 11] = [
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
];

#[derive(Default)]
struct Totals {
    count: u64,
    seconds: f64,
    /// Contagem por balde, não acumulada; `render` acumula.
    buckets: [u64; BUCKETS.len()],
}

#[derive(Default)]
pub struct Metrics {
    /// (método, rota, status) → total e tempo somado.
    requests: Mutex<BTreeMap<(String, String, u16), Totals>>,
    /// Resultado da entrega de webhooks: `delivered` ou `dead_letter`.
    webhooks: Mutex<BTreeMap<&'static str, u64>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Metrics {
    pub fn webhook(&self, result: &'static str) {
        *lock(&self.webhooks).entry(result).or_default() += 1;
    }

    fn request(&self, method: &str, route: &str, status: u16, seconds: f64) {
        let mut requests = lock(&self.requests);
        let totals = requests
            .entry((method.to_owned(), route.to_owned(), status))
            .or_default();
        totals.count += 1;
        totals.seconds += seconds;
        if let Some(at) = BUCKETS.iter().position(|limit| seconds <= *limit) {
            totals.buckets[at] += 1;
        }
    }

    /// Texto no formato de exposição do Prometheus (0.0.4).
    pub fn render(&self, ws_subscribers: usize) -> String {
        let mut out = String::new();
        out.push_str("# HELP ferrux_api_requests_total Requisições atendidas.\n# TYPE ferrux_api_requests_total counter\n");
        let requests = lock(&self.requests);
        for ((method, route, status), t) in requests.iter() {
            let _ = writeln!(
                out,
                "ferrux_api_requests_total{{method=\"{method}\",route=\"{route}\",status=\"{status}\"}} {}",
                t.count
            );
        }
        out.push_str("# HELP ferrux_api_request_seconds Duração das requisições.\n# TYPE ferrux_api_request_seconds histogram\n");
        for ((method, route, status), t) in requests.iter() {
            let labels = format!("method=\"{method}\",route=\"{route}\",status=\"{status}\"");
            let mut cumulative = 0;
            for (limit, n) in BUCKETS.iter().zip(t.buckets) {
                cumulative += n;
                let _ = writeln!(
                    out,
                    "ferrux_api_request_seconds_bucket{{{labels},le=\"{limit}\"}} {cumulative}"
                );
            }
            let _ = writeln!(
                out,
                "ferrux_api_request_seconds_bucket{{{labels},le=\"+Inf\"}} {}",
                t.count
            );
            let _ = writeln!(
                out,
                "ferrux_api_request_seconds_sum{{{labels}}} {}",
                t.seconds
            );
            let _ = writeln!(
                out,
                "ferrux_api_request_seconds_count{{{labels}}} {}",
                t.count
            );
        }
        drop(requests);
        out.push_str("# HELP ferrux_api_webhooks_total Entregas de webhook por resultado final.\n# TYPE ferrux_api_webhooks_total counter\n");
        for (result, n) in lock(&self.webhooks).iter() {
            let _ = writeln!(out, "ferrux_api_webhooks_total{{result=\"{result}\"}} {n}");
        }
        let _ = writeln!(
            out,
            "# HELP ferrux_api_ws_subscribers Conexões WebSocket abertas.\n# TYPE ferrux_api_ws_subscribers gauge\nferrux_api_ws_subscribers {ws_subscribers}"
        );
        out
    }
}

/// Camada de rota: guarda o modelo da rota na resposta.
pub async fn route_layer(request: Request, next: Next) -> Response {
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map(|m| m.as_str().to_owned());
    let mut response = next.run(request).await;
    if let Some(route) = route {
        response.extensions_mut().insert(Route(route));
    }
    response
}

/// Conta a requisição e escreve uma linha JSON em stderr.
pub(crate) fn record(
    metrics: &Metrics,
    method: &str,
    request_id: &str,
    started: Instant,
    response: &Response,
) {
    let route = response
        .extensions()
        .get::<Route>()
        .map_or("unmatched", |r| r.0.as_str());
    // Método vem do cliente: fora da lista, um rótulo só.
    let method = match method {
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS" => method,
        _ => "OTHER",
    };
    let status = response.status().as_u16();
    let seconds = started.elapsed().as_secs_f64();
    metrics.request(method, route, status, seconds);
    let line = serde_json::json!({
        "ts": crate::state::now_unix(),
        "level": if status >= 500 { "error" } else { "info" },
        "msg": "request",
        "request_id": request_id,
        "method": method,
        "route": route,
        "status": status,
        "duration_ms": (seconds * 1000.0).round(),
    });
    eprintln!("{line}");
}
