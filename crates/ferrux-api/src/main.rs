//! Servidor da API. Configuração por variáveis de ambiente (veja o README).

use std::sync::Arc;

use ferrux_api::config::Config;
use ferrux_api::router;
use ferrux_api::state::AppState;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;
    let address = std::env::var("FERRUX_LISTEN").unwrap_or_else(|_| "127.0.0.1:8080".into());
    let listener = tokio::net::TcpListener::bind(&address).await?;
    eprintln!("ferrux-api ouvindo em {}", listener.local_addr()?);
    axum::serve(listener, router(Arc::new(AppState::new(config))))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

/// Ctrl-C ou SIGTERM (o sinal que Docker e Kubernetes enviam ao parar).
async fn shutdown_signal() {
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        () = terminate => {}
    }
    eprintln!("ferrux-api: desligando, aguardando requisições em curso");
}
