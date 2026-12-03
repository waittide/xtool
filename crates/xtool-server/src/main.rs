use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Context;
use clap::Parser;
use tokio::net::TcpListener;
use tracing::info;
use tracing_subscriber::EnvFilter;
use xtool_server::{AppState, RuntimeMode, ServerConfig, build_router};

#[derive(Debug, Parser)]
#[command(
    name = "xtool-server",
    version,
    about = "XTool Web & Local Toolbox Server"
)]
struct Cli {
    /// Socket address to listen on (defaults to loopback for safety)
    #[arg(long, env = "XTOOL_BIND", default_value = "127.0.0.1:8092")]
    bind: SocketAddr,

    /// Data directory for config.toml, workspaces, and model cache
    #[arg(long, env = "XTOOL_DATA_DIR", default_value = "./data")]
    data_dir: PathBuf,

    /// Optional access password (required when binding a non-loopback address)
    #[arg(long, env = "XTOOL_PASSWORD")]
    password: Option<String>,

    /// Path or binary name for ffmpeg
    #[arg(long, env = "XTOOL_FFMPEG_BIN", default_value = "ffmpeg")]
    ffmpeg_bin: String,

    /// Optional external frontend dist directory overriding embedded assets
    #[arg(long, env = "XTOOL_WEB_DIR")]
    web_dir: Option<PathBuf>,

    /// Explicit allowed CORS origins (repeatable or comma-separated)
    #[arg(
        long = "cors-allow-origin",
        env = "XTOOL_CORS_ALLOW_ORIGINS",
        value_delimiter = ','
    )]
    cors_allow_origins: Vec<String>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,tower_http=info")),
        )
        .init();

    let cli = Cli::parse();
    let password_enabled = cli
        .password
        .as_deref()
        .is_some_and(|p| !p.trim().is_empty());

    if !cli.bind.ip().is_loopback() && !password_enabled {
        anyhow::bail!(
            "refusing to bind xtool-server on non-loopback address {} without --password / XTOOL_PASSWORD",
            cli.bind
        );
    }

    let listener = TcpListener::bind(cli.bind)
        .await
        .with_context(|| format!("failed to bind {}", cli.bind))?;
    let bound_addr = listener.local_addr()?;

    let cors = cli.cors_allow_origins.clone();
    let state = AppState::init(ServerConfig {
        data_dir: cli.data_dir,
        password: cli.password,
        launch_token: None,
        ffmpeg_bin: cli.ffmpeg_bin,
        external_web_dir: cli.web_dir,
        cors_allow_origins: cli.cors_allow_origins,
        runtime_mode: RuntimeMode::Web,
        bind_addr: Some(bound_addr),
    })?;

    let router = build_router(state, &cors);
    info!(
        addr = %bound_addr,
        build_id = %xtool_server::BUILD_ID,
        "xtool-server listening"
    );

    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("xtool-server exited unexpectedly")?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}
