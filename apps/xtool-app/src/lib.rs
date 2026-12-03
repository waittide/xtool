//! XTool Tauri v2 desktop wrapper:
//! - Spawns the unified `xtool-server` loopback gateway on `127.0.0.1:0` with a per-launch token
//! - Invalidates stale WebView HTTP caches automatically when `BUILD_ID` changes on startup/upgrade
//! - Persists all user state server-side in `<app_data_dir>/config.toml` so ephemeral ports never
//!   cause client preference loss
//! - Exposes minimal native file/folder picker IPC commands

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
use tracing_subscriber::EnvFilter;
use xtool_core::http::generate_random_hex;
use xtool_core::persist::atomic_write;
use xtool_server::{BUILD_ID, RunningServer, RuntimeMode, ServerConfig};

struct ServerLifecycleState(Mutex<Option<RunningServer>>);

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_writer(std::io::stderr)
        .try_init();
}

fn external_dist_dir_from_env() -> Option<PathBuf> {
    std::env::var_os("XTOOL_APP_DIST_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn parse_headless_addr() -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--headless-gateway" {
            return Some(args.next().unwrap_or_else(|| "127.0.0.1:0".to_string()));
        }
        if let Some(val) = arg.strip_prefix("--headless-gateway=") {
            return Some(if val.is_empty() {
                "127.0.0.1:0".to_string()
            } else {
                val.to_string()
            });
        }
    }
    std::env::var("XTOOL_APP_HEADLESS_ADDR")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn run_headless_gateway(raw_addr: &str) -> anyhow::Result<()> {
    let bind_addr: SocketAddr = raw_addr.parse()?;
    if !bind_addr.ip().is_loopback() {
        anyhow::bail!(
            "headless desktop gateway must bind to loopback (got {})",
            bind_addr.ip()
        );
    }
    let data_dir = std::env::var_os("XTOOL_APP_DATA_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("xtool-app-headless"));
    let dist_dir = external_dist_dir_from_env();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        let mut server = RunningServer::start(
            bind_addr,
            ServerConfig {
                data_dir,
                external_web_dir: dist_dir,
                runtime_mode: RuntimeMode::Desktop,
                ..Default::default()
            },
        )
        .await?;
        tracing::info!(url = %server.url, build_id = %BUILD_ID, "headless xtool-app gateway ready");
        let _ = tokio::signal::ctrl_c().await;
        server.shutdown(Duration::from_secs(5)).await;
        Ok(())
    })
}

/// Returns true when the app build id changed since the last launch, signaling that
/// the WebView HTTP asset cache should be cleared before loading the new UI.
fn should_invalidate_webview_cache(data_dir: &Path) -> bool {
    let marker = data_dir.join(".last_build_id");
    let prev = std::fs::read_to_string(&marker).unwrap_or_default();
    if prev.trim() == BUILD_ID {
        return false;
    }
    let _ = atomic_write(&marker, BUILD_ID);
    true
}

#[tauri::command]
async fn pick_local_file(app: AppHandle, extensions: Vec<String>) -> Option<String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut builder = app.dialog().file();
    if !extensions.is_empty() {
        let refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
        builder = builder.add_filter("Supported Files", &refs);
    }
    builder.pick_file(move |picked| {
        let path = picked
            .and_then(|fp| fp.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned());
        let _ = tx.send(path);
    });
    rx.await.ok().flatten()
}

#[tauri::command]
async fn pick_local_folder(app: AppHandle) -> Option<String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_folder(move |picked| {
        let path = picked
            .and_then(|fp| fp.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned());
        let _ = tx.send(path);
    });
    rx.await.ok().flatten()
}

pub fn run() {
    init_tracing();

    if let Some(headless_addr) = parse_headless_addr() {
        if let Err(err) = run_headless_gateway(&headless_addr) {
            eprintln!("Failed to run headless XTool gateway: {err}");
            std::process::exit(1);
        }
        return;
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![pick_local_file, pick_local_folder])
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| PathBuf::from("./data"));
            let _ = std::fs::create_dir_all(&data_dir);
            let dist_dir = external_dist_dir_from_env();

            let cache_stale = should_invalidate_webview_cache(&data_dir);

            let launch_token = generate_random_hex(32);
            let boot_nonce = generate_random_hex(6);
            let bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
            let server = tauri::async_runtime::block_on(RunningServer::start(
                bind_addr,
                ServerConfig {
                    data_dir,
                    password: None,
                    launch_token: Some(launch_token.clone()),
                    ffmpeg_bin: std::env::var("XTOOL_FFMPEG_BIN")
                        .unwrap_or_else(|_| "ffmpeg".to_string()),
                    external_web_dir: dist_dir,
                    cors_allow_origins: Vec::new(),
                    runtime_mode: RuntimeMode::Desktop,
                    bind_addr: None,
                },
            ))?;

            let boot_url = format!(
                "{}/?v={}&boot={}#_app_boot={}",
                server.url, BUILD_ID, boot_nonce, launch_token
            );
            tracing::info!(
                url = %server.url,
                build_id = %BUILD_ID,
                cache_cleared = cache_stale,
                "started XTool local loopback gateway"
            );

            app.manage(ServerLifecycleState(Mutex::new(Some(server))));

            let parsed_url: tauri::Url = boot_url.parse()?;
            let window = tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::External(parsed_url),
            )
            .title("XTool")
            .inner_size(1280.0, 840.0)
            .min_inner_size(900.0, 640.0)
            .resizable(true)
            .center()
            .build()?;

            if cache_stale && let Err(err) = window.clear_all_browsing_data() {
                tracing::warn!(error = %err, "failed clearing WebView cache after build upgrade");
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building XTool Tauri application");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event
            && let Some(lifecycle) = app_handle.try_state::<ServerLifecycleState>()
            && let Ok(mut guard) = lifecycle.0.lock()
            && let Some(mut server) = guard.take()
        {
            tauri::async_runtime::block_on(server.shutdown(Duration::from_secs(5)));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_id_marker_invalidates_only_on_change() {
        let dir =
            std::env::temp_dir().join(format!("xtool-app-cache-test-{}", generate_random_hex(6)));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(should_invalidate_webview_cache(&dir));
        assert!(!should_invalidate_webview_cache(&dir));
        std::fs::write(dir.join(".last_build_id"), "0.0.1-old").unwrap();
        assert!(should_invalidate_webview_cache(&dir));
        assert!(!should_invalidate_webview_cache(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
