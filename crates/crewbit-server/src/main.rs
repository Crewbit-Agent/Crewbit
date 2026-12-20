#![forbid(unsafe_code)]

use crewbit_core::Config;
use crewbit_server::build_app;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let config = Config::from_env()?;
    let filter = EnvFilter::try_new(config.log_level.to_string())?;
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .try_init()?;

    let index_file = config.web_dir.join("index.html");
    if !index_file.is_file() {
        return Err(format!(
            "built SPA not found at {}; build web first and set CREWBIT_WEB_DIR",
            index_file.display()
        )
        .into());
    }

    let app = build_app(&config).await.map_err(|error| {
        // Never echo database details; the store error path is already safe.
        format!("failed to open the persistent store: {error}")
    })?;
    let listener = TcpListener::bind(config.bind).await?;
    tracing::info!(address = %config.bind, "crewbit server listening");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::error!(%error, "failed to install Ctrl+C handler");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::error!(%error, "failed to install SIGTERM handler");
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("shutdown signal received");
}
