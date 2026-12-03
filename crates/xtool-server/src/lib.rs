//! Unified Axum server library shared between standalone Web deployment (`xtool-server`)
//! and Tauri v2 desktop loopback gateway (`xtool-app`).

pub mod routes;
pub mod static_files;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use axum::Router;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderValue, ORIGIN};
use axum::http::{Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::Response;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use xtool_core::config::AppConfig;
use xtool_core::http::{AuthConfig, EventBus, RequestSecurityPolicy, error_json_response};
use xtool_core::workspace::WorkspaceManager;
use xtool_subtitle::SubtitleManager;
use xtool_translate::TranslateManager;

pub use static_files::BUILD_ID;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeMode {
    Web,
    Desktop,
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub data_dir: PathBuf,
    pub password: Option<String>,
    pub launch_token: Option<String>,
    pub ffmpeg_bin: String,
    pub external_web_dir: Option<PathBuf>,
    pub cors_allow_origins: Vec<String>,
    pub runtime_mode: RuntimeMode,
    pub bind_addr: Option<SocketAddr>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            data_dir: PathBuf::from("./data"),
            password: None,
            launch_token: None,
            ffmpeg_bin: "ffmpeg".to_string(),
            external_web_dir: None,
            cors_allow_origins: Vec::new(),
            runtime_mode: RuntimeMode::Web,
            bind_addr: None,
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub data_dir: PathBuf,
    pub config_path: PathBuf,
    pub config: Arc<RwLock<AppConfig>>,
    pub workspace: WorkspaceManager,
    pub events: EventBus,
    pub translate: TranslateManager,
    pub subtitle: SubtitleManager,
    pub auth: AuthConfig,
    pub security: RequestSecurityPolicy,
    pub runtime_mode: RuntimeMode,
    pub ffmpeg_bin: String,
    pub external_web_dir: Option<PathBuf>,
}

impl AppState {
    pub fn init(cfg: ServerConfig) -> anyhow::Result<Self> {
        std::fs::create_dir_all(&cfg.data_dir)
            .with_context(|| format!("failed creating data_dir {}", cfg.data_dir.display()))?;
        let config_path = cfg.data_dir.join("config.toml");
        let app_config = AppConfig::load_or_default(&config_path)
            .with_context(|| format!("failed loading {}", config_path.display()))?;
        let config = Arc::new(RwLock::new(app_config));
        let workspace = WorkspaceManager::new(&cfg.data_dir)?;
        let events = EventBus::new(512);
        let translate =
            TranslateManager::new(Arc::clone(&config), workspace.clone(), events.clone())?;
        let subtitle = SubtitleManager::new(
            &cfg.data_dir,
            cfg.ffmpeg_bin.clone(),
            Arc::clone(&config),
            workspace.clone(),
            events.clone(),
            translate.clone(),
        )?;
        let auth = AuthConfig::new(cfg.password, cfg.launch_token);
        let security = RequestSecurityPolicy::new(cfg.bind_addr, &cfg.cors_allow_origins);

        Ok(Self {
            data_dir: cfg.data_dir,
            config_path,
            config,
            workspace,
            events,
            translate,
            subtitle,
            auth,
            security,
            runtime_mode: cfg.runtime_mode,
            ffmpeg_bin: cfg.ffmpeg_bin,
            external_web_dir: cfg.external_web_dir,
        })
    }
}

async fn security_middleware(State(state): State<AppState>, req: Request, next: Next) -> Response {
    if let Err(resp) = state.security.validate_request_headers(req.headers()) {
        return resp;
    }
    next.run(req).await
}

async fn auth_middleware(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let query_token = req.uri().query().and_then(|q| {
        q.split('&').find_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            if k == "token" { Some(v) } else { None }
        })
    });
    if !state
        .auth
        .is_request_authenticated(req.headers(), query_token)
    {
        return error_json_response(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Authentication required",
        );
    }
    next.run(req).await
}

pub fn build_router(state: AppState, cors_allow_origins: &[String]) -> Router {
    let translate_router =
        xtool_translate::http::router(xtool_translate::http::TranslateHttpState {
            manager: state.translate.clone(),
            allow_local_paths: state.runtime_mode == RuntimeMode::Desktop,
        });
    let subtitle_router = xtool_subtitle::http::router(xtool_subtitle::http::SubtitleHttpState {
        manager: state.subtitle.clone(),
        allow_local_paths: state.runtime_mode == RuntimeMode::Desktop,
    });

    let protected_api = Router::new()
        .nest(
            "/system",
            routes::system::protected_router().with_state(state.clone()),
        )
        .nest("/translate", translate_router)
        .nest("/subtitle", subtitle_router)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ));

    let api_router = Router::new()
        .nest(
            "/system",
            routes::system::public_router().with_state(state.clone()),
        )
        .merge(protected_api)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            security_middleware,
        ));

    let mut router = Router::new()
        .fallback(static_files::serve_spa)
        .with_state(state)
        .nest("/api", api_router)
        // Allow large audio/video uploads (up to 4 GiB)
        .layer(DefaultBodyLimit::max(4 * 1024 * 1024 * 1024))
        .layer(CompressionLayer::new())
        .layer(TraceLayer::new_for_http());

    let parsed_origins: Vec<HeaderValue> = cors_allow_origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o.trim().trim_end_matches('/')).ok())
        .collect();
    if !parsed_origins.is_empty() {
        let cors = CorsLayer::new()
            .allow_origin(parsed_origins)
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
                Method::OPTIONS,
            ])
            .allow_headers([AUTHORIZATION, CONTENT_TYPE, ACCEPT, ORIGIN])
            .allow_credentials(true);
        router = router.layer(cors);
    }

    router
}

/// Handle for an embedded loopback server (used by Tauri desktop client and integration tests).
pub struct RunningServer {
    pub addr: SocketAddr,
    pub url: String,
    pub state: AppState,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join_handle: Option<JoinHandle<()>>,
}

impl RunningServer {
    pub async fn start(bind_addr: SocketAddr, mut cfg: ServerConfig) -> anyhow::Result<Self> {
        let listener = TcpListener::bind(bind_addr)
            .await
            .with_context(|| format!("failed to bind {bind_addr}"))?;
        let bound_addr = listener.local_addr()?;
        cfg.bind_addr = Some(bound_addr);
        let cors_origins = cfg.cors_allow_origins.clone();
        let state = AppState::init(cfg)?;
        let router = build_router(state.clone(), &cors_origins);

        let (tx, rx) = oneshot::channel();
        let handle = tokio::spawn(async move {
            let server = axum::serve(listener, router).with_graceful_shutdown(async move {
                let _ = rx.await;
            });
            if let Err(err) = server.await {
                tracing::error!(error = %err, "xtool server terminated with error");
            }
        });

        let url = format!("http://127.0.0.1:{}", bound_addr.port());
        Ok(Self {
            addr: bound_addr,
            url,
            state,
            shutdown_tx: Some(tx),
            join_handle: Some(handle),
        })
    }

    pub async fn shutdown(&mut self, timeout: Duration) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.join_handle.take() {
            let _ = tokio::time::timeout(timeout, handle).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::header::{CACHE_CONTROL, HOST};
    use tower::ServiceExt;

    #[tokio::test]
    async fn health_and_no_store_html_headers() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::init(ServerConfig {
            data_dir: dir.path().to_path_buf(),
            ..Default::default()
        })
        .unwrap();
        let app = build_router(state, &[]);

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/system/health")
                    .header(HOST, "127.0.0.1:8092")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let html = app
            .oneshot(
                Request::builder()
                    .uri("/")
                    .header(HOST, "127.0.0.1:8092")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(html.status(), StatusCode::OK);
        let cc = html
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(cc.contains("no-store"), "HTML must use no-store, got: {cc}");
    }

    #[tokio::test]
    async fn desktop_launch_token_protects_api() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::init(ServerConfig {
            data_dir: dir.path().to_path_buf(),
            launch_token: Some("secret-boot".into()),
            runtime_mode: RuntimeMode::Desktop,
            ..Default::default()
        })
        .unwrap();
        let app = build_router(state, &[]);

        // Protected route without token -> 401
        let unauth = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/system/preferences")
                    .header(HOST, "127.0.0.1:8092")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

        // With launch token header -> 200
        let authed = app
            .oneshot(
                Request::builder()
                    .uri("/api/system/preferences")
                    .header(HOST, "127.0.0.1:8092")
                    .header(xtool_core::http::LAUNCH_TOKEN_HEADER, "secret-boot")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(authed.status(), StatusCode::OK);
    }
}
