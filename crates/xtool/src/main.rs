use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Context;
use clap::{Args, Parser, Subcommand};
use tokio::net::TcpListener;
use tracing::info;
use tracing_subscriber::EnvFilter;
use xtool_core::config::AppConfig;
use xtool_server::{AppState, RuntimeMode, ServerConfig, build_router};

const DEFAULT_DATA_DIR: &str = "./data";

#[derive(Debug, Parser)]
#[command(name = "xtool", version, about = "XTool CLI & Gateway")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Start the XTool HTTP gateway server
    Serve(ServeArgs),
}

#[derive(Debug, Args)]
struct ServeArgs {
    /// Socket address to listen on (defaults to loopback for safety)
    #[arg(long, default_value = "127.0.0.1:8092")]
    bind: SocketAddr,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,tower_http=info")),
        )
        .init();

    match cli.command {
        Commands::Serve(args) => run_serve(args).await,
    }
}

async fn run_serve(args: ServeArgs) -> anyhow::Result<()> {
    let data_dir = PathBuf::from(DEFAULT_DATA_DIR);
    let config_path = data_dir.join("config.toml");
    let file_cfg = AppConfig::load_or_default(&config_path)
        .with_context(|| format!("failed loading {}", config_path.display()))?;
    let server_cfg = file_cfg.server;

    let password_enabled = server_cfg
        .password
        .as_deref()
        .is_some_and(|p| !p.trim().is_empty());

    if !args.bind.ip().is_loopback() && !password_enabled {
        anyhow::bail!(
            "refusing to bind xtool on non-loopback address {} without [server].password in {}",
            args.bind,
            config_path.display()
        );
    }

    let listener = TcpListener::bind(args.bind)
        .await
        .with_context(|| format!("failed to bind {}", args.bind))?;
    let bound_addr = listener.local_addr()?;

    let ffmpeg_bin = if server_cfg.ffmpeg_bin.trim().is_empty() {
        "ffmpeg".to_string()
    } else {
        server_cfg.ffmpeg_bin
    };
    let cors = server_cfg.cors_allow_origins.clone();

    let state = AppState::init(ServerConfig {
        data_dir,
        password: server_cfg.password,
        launch_token: None,
        ffmpeg_bin,
        external_web_dir: server_cfg.web_dir,
        cors_allow_origins: server_cfg.cors_allow_origins,
        runtime_mode: RuntimeMode::Web,
        bind_addr: Some(bound_addr),
    })?;

    let router = build_router(state, &cors);
    info!(
        addr = %bound_addr,
        build_id = %xtool_server::BUILD_ID,
        "xtool gateway listening"
    );

    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("xtool gateway exited unexpectedly")?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_serve_default_bind() {
        let cli = Cli::try_parse_from(["xtool", "serve"]).unwrap();
        let Commands::Serve(args) = cli.command;
        assert_eq!(args.bind, "127.0.0.1:8092".parse::<SocketAddr>().unwrap());
    }

    #[test]
    fn parse_serve_custom_bind() {
        let cli = Cli::try_parse_from(["xtool", "serve", "--bind", "0.0.0.0:9000"]).unwrap();
        let Commands::Serve(args) = cli.command;
        assert_eq!(args.bind, "0.0.0.0:9000".parse::<SocketAddr>().unwrap());
    }

    #[test]
    fn rejects_missing_subcommand_alias_and_extra_flags() {
        assert!(Cli::try_parse_from(["xtool"]).is_err());
        assert!(Cli::try_parse_from(["xtool", "server"]).is_err());
        assert!(Cli::try_parse_from(["xtool", "info"]).is_err());
        assert!(Cli::try_parse_from(["xtool", "serve", "--password", "secret"]).is_err());
        assert!(Cli::try_parse_from(["xtool", "serve", "--data-dir", "./tmp"]).is_err());
    }
}
