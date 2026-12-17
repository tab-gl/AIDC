//! AIDC backend entry point: structured logging, validated configuration,
//! migrations, and an Axum server with graceful shutdown.

use std::time::Duration;

use aidc_backend::config::Config;
use tokio::signal;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,aidc_backend=info")),
        )
        .with_target(false)
        .init();

    let config = match Config::from_env() {
        Ok(config) => config,
        Err(err) => {
            tracing::error!(error = %err, "invalid configuration");
            eprintln!("aidc-backend: invalid configuration: {err}");
            std::process::exit(2);
        }
    };

    let bind_addr = config.bind_addr;
    let (app, _state) = match aidc_backend::build_app(config).await {
        Ok(built) => built,
        Err(err) => {
            tracing::error!(error = %err, "startup failed");
            eprintln!("aidc-backend: startup failed: {err}");
            std::process::exit(1);
        }
    };

    let listener = match tokio::net::TcpListener::bind(bind_addr).await {
        Ok(listener) => listener,
        Err(err) => {
            tracing::error!(error = %err, %bind_addr, "bind failed");
            std::process::exit(1);
        }
    };
    tracing::info!(%bind_addr, "aidc-backend listening");

    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal());

    if let Err(err) = server.await {
        tracing::error!(error = %err, "server error");
        std::process::exit(1);
    }
    tracing::info!("aidc-backend stopped");
}

/// SIGTERM (container stop) or Ctrl-C; give in-flight requests a moment to finish.
async fn shutdown_signal() {
    let ctrl_c = async {
        if signal::ctrl_c().await.is_err() {
            // No controlling terminal (e.g. some containers): park until SIGTERM.
            std::future::pending::<()>().await;
        }
    };
    let terminate = async {
        match signal::unix::signal(signal::unix::SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    // Small drain window so the load balancer stops routing before the listener closes.
    tokio::time::sleep(Duration::from_millis(250)).await;
}
