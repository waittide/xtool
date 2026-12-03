//! System routes: runtime info, authentication/bootstrap, preferences, LLM/ASR providers, SSE events.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use axum::extract::{Path, Query, State};
use axum::http::header::SET_COOKIE;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use xtool_core::config::{AsrProviderConfig, LlmSourceConfig, UiPreferences};
use xtool_core::http::{ApiError, ApiResult};
use xtool_core::language::Language;
use xtool_core::llm::{ApiStyle, LlmClient, LlmConfig};

use crate::static_files::BUILD_ID;
use crate::{AppState, RuntimeMode};

pub fn public_router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/info", get(system_info))
        .route("/login", post(login))
        .route("/bootstrap", post(bootstrap))
        .route("/logout", post(logout))
}

pub fn protected_router() -> Router<AppState> {
    Router::new()
        .route("/languages", get(list_languages))
        .route("/events", get(events_sse))
        .route("/preferences", get(get_preferences).put(update_preferences))
        .route("/providers/llm-sources", get(list_llm_sources))
        .route(
            "/providers/llm-sources/probe-models",
            post(probe_llm_source_models),
        )
        .route(
            "/providers/llm-sources/{id}",
            put(upsert_llm_source).delete(delete_llm_source),
        )
        .route("/providers/llm", get(list_llm_providers))
        .route("/providers/llm/instance", post(upsert_llm_instance))
        .route("/providers/llm/instance/delete", post(delete_llm_instance))
        .route("/providers/llm/test", post(test_llm_instance))
        .route(
            "/providers/llm/{name}",
            put(upsert_llm_provider).delete(delete_llm_provider),
        )
        .route("/providers/llm/{name}/models", post(fetch_llm_models))
        .route("/providers/asr", get(list_asr_providers))
        .route(
            "/providers/asr/{name}",
            put(upsert_asr_provider).delete(delete_asr_provider),
        )
        .route("/providers/asr/{name}/test", post(test_asr_provider))
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    version: &'static str,
    build_id: &'static str,
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        build_id: BUILD_ID,
    })
}

#[derive(Serialize)]
struct Capabilities {
    translate: bool,
    subtitle: bool,
    remote_asr: bool,
    local_onnx: bool,
    local_whisper: bool,
    local_ocr: bool,
    remote_ocr: bool,
    diarize: bool,
    desktop_native_fs: bool,
}

#[derive(Serialize)]
struct SystemInfoResponse {
    version: &'static str,
    build_id: &'static str,
    runtime_mode: RuntimeMode,
    auth_required: bool,
    authenticated: bool,
    ffmpeg_available: bool,
    ffmpeg_version: Option<String>,
    data_dir: Option<String>,
    capabilities: Capabilities,
}

fn probe_ffmpeg(bin: &str) -> (bool, Option<String>) {
    static CACHE: OnceLock<(String, bool, Option<String>)> = OnceLock::new();
    let run_probe = || match std::process::Command::new(bin).arg("-version").output() {
        Ok(out) if out.status.success() => {
            let line = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .map(|l| l.trim().to_string());
            (true, line)
        }
        _ => (false, None),
    };
    let cached = CACHE.get_or_init(|| {
        let (ok, ver) = run_probe();
        (bin.to_string(), ok, ver)
    });
    if cached.0 == bin {
        (cached.1, cached.2.clone())
    } else {
        run_probe()
    }
}

const API_KEY_MASK_MARKER: &str = "••••";

fn mask_api_key(key: &str) -> String {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        return format!("{API_KEY_MASK_MARKER}{API_KEY_MASK_MARKER}");
    }
    let prefix: String = chars.iter().take(3).collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}{API_KEY_MASK_MARKER}{suffix}")
}

fn is_masked_api_key(key: &str) -> bool {
    key.contains(API_KEY_MASK_MARKER)
}

fn mask_llm_sources(
    sources: &BTreeMap<String, LlmSourceConfig>,
) -> BTreeMap<String, LlmSourceConfig> {
    sources
        .iter()
        .map(|(k, v)| {
            let mut cloned = v.clone();
            cloned.api_key = mask_api_key(&cloned.api_key);
            (k.clone(), cloned)
        })
        .collect()
}

fn mask_llm_providers(providers: &BTreeMap<String, LlmConfig>) -> BTreeMap<String, LlmConfig> {
    providers
        .iter()
        .map(|(k, v)| {
            let mut cloned = v.clone();
            cloned.api_key = mask_api_key(&cloned.api_key);
            (k.clone(), cloned)
        })
        .collect()
}

fn mask_asr_providers(
    providers: &BTreeMap<String, AsrProviderConfig>,
) -> BTreeMap<String, AsrProviderConfig> {
    providers
        .iter()
        .map(|(k, v)| {
            let mut cloned = v.clone();
            cloned.api_key = mask_api_key(&cloned.api_key);
            (k.clone(), cloned)
        })
        .collect()
}

async fn system_info(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Json<SystemInfoResponse> {
    let authenticated = state.auth.is_request_authenticated(&headers, None);
    let (ffmpeg_available, ffmpeg_version) = probe_ffmpeg(&state.ffmpeg_bin);
    Json(SystemInfoResponse {
        version: env!("CARGO_PKG_VERSION"),
        build_id: BUILD_ID,
        runtime_mode: state.runtime_mode,
        auth_required: state.auth.requires_auth(),
        authenticated,
        ffmpeg_available,
        ffmpeg_version: authenticated.then_some(ffmpeg_version).flatten(),
        data_dir: authenticated.then(|| state.data_dir.display().to_string()),
        capabilities: Capabilities {
            translate: true,
            subtitle: true,
            remote_asr: true,
            local_onnx: xtool_subtitle::HAS_LOCAL_ASR,
            local_whisper: false,
            local_ocr: xtool_subtitle::HAS_LOCAL_OCR,
            remote_ocr: true,
            diarize: xtool_subtitle::HAS_LOCAL_ASR,
            desktop_native_fs: state.runtime_mode == RuntimeMode::Desktop,
        },
    })
}

#[derive(Deserialize)]
struct LoginRequest {
    password: String,
}

#[derive(Serialize)]
struct AuthResponse {
    authenticated: bool,
    token: String,
}

async fn login(
    State(state): State<AppState>,
    Json(req): Json<LoginRequest>,
) -> ApiResult<Response> {
    if state.auth.password.is_none() {
        return Err(ApiError::bad_request(
            "password authentication is not enabled",
        ));
    }
    if !state.auth.verify_password(&req.password) {
        return Err(ApiError::unauthorized("invalid password"));
    }
    let mut res = Json(AuthResponse {
        authenticated: true,
        token: state.auth.session_secret.clone(),
    })
    .into_response();
    if let Ok(cookie) = HeaderValue::from_str(&state.auth.session_cookie_header()) {
        res.headers_mut().insert(SET_COOKIE, cookie);
    }
    Ok(res)
}

#[derive(Deserialize)]
struct BootstrapRequest {
    token: String,
}

async fn bootstrap(
    State(state): State<AppState>,
    Json(req): Json<BootstrapRequest>,
) -> ApiResult<Response> {
    if !state.auth.verify_launch_token(&req.token) {
        return Err(ApiError::unauthorized("invalid launch token"));
    }
    let mut res = Json(AuthResponse {
        authenticated: true,
        token: state.auth.session_secret.clone(),
    })
    .into_response();
    if let Ok(cookie) = HeaderValue::from_str(&state.auth.session_cookie_header()) {
        res.headers_mut().insert(SET_COOKIE, cookie);
    }
    Ok(res)
}

async fn logout() -> Response {
    let mut res = StatusCode::NO_CONTENT.into_response();
    if let Ok(cookie) = HeaderValue::from_str(&xtool_core::http::AuthConfig::clear_cookie_header())
    {
        res.headers_mut().insert(SET_COOKIE, cookie);
    }
    res
}

#[derive(Serialize)]
struct LanguageItem {
    code: &'static str,
    name: &'static str,
}

async fn list_languages() -> Json<Vec<LanguageItem>> {
    Json(
        Language::ALL
            .iter()
            .map(|l| LanguageItem {
                code: l.code(),
                name: l.display_name(),
            })
            .collect(),
    )
}

#[derive(Deserialize)]
struct EventsQuery {
    topic: Option<String>,
}

async fn events_sse(
    State(state): State<AppState>,
    Query(q): Query<EventsQuery>,
) -> impl IntoResponse {
    state.events.sse_response(q.topic)
}

async fn get_preferences(State(state): State<AppState>) -> Json<UiPreferences> {
    Json(state.config.read().preferences.clone())
}

async fn update_preferences(
    State(state): State<AppState>,
    Json(prefs): Json<UiPreferences>,
) -> ApiResult<Json<UiPreferences>> {
    let updated = {
        let mut cfg = state.config.write();
        cfg.preferences = prefs.clone();
        cfg.save(&state.config_path)
            .map_err(|e| ApiError::internal(format!("failed to save preferences: {e}")))?;
        cfg.preferences.clone()
    };
    Ok(Json(updated))
}

async fn list_llm_sources(
    State(state): State<AppState>,
) -> Json<BTreeMap<String, LlmSourceConfig>> {
    Json(mask_llm_sources(&state.config.read().llm_sources))
}

#[derive(Serialize)]
struct LlmSnapshotResponse {
    sources: BTreeMap<String, LlmSourceConfig>,
    providers: BTreeMap<String, LlmConfig>,
}

async fn upsert_llm_source(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(mut source): Json<LlmSourceConfig>,
) -> ApiResult<Json<LlmSnapshotResponse>> {
    let key = id.trim().to_string();
    if key.is_empty() {
        return Err(ApiError::bad_request("source id cannot be empty"));
    }
    if source.base_url.trim().is_empty() {
        return Err(ApiError::bad_request("base_url is required"));
    }
    let snapshot = {
        let mut cfg = state.config.write();
        if is_masked_api_key(&source.api_key) {
            if let Some(prev) = cfg.llm_sources.get(&key) {
                source.api_key = prev.api_key.clone();
            } else if let Some(prev) = cfg
                .llm_providers
                .iter()
                .find(|(k, v)| v.source_id.as_deref() == Some(key.as_str()) || *k == &key)
                .map(|(_, v)| v)
            {
                source.api_key = prev.api_key.clone();
            }
        }
        cfg.llm_sources.insert(key.clone(), source.clone());
        // Keep child model instances synchronized with source connection settings
        for inst in cfg.llm_providers.values_mut() {
            if inst.source_id.as_deref() == Some(key.as_str()) {
                inst.api_style = source.api_style;
                inst.base_url = source.base_url.clone();
                inst.api_key = source.api_key.clone();
                if inst.temperature.is_none() {
                    inst.temperature = source.temperature;
                }
            }
        }
        cfg.save(&state.config_path)
            .map_err(|e| ApiError::internal(format!("failed to save config: {e}")))?;
        LlmSnapshotResponse {
            sources: mask_llm_sources(&cfg.llm_sources),
            providers: mask_llm_providers(&cfg.llm_providers),
        }
    };
    Ok(Json(snapshot))
}

async fn delete_llm_source(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<LlmSnapshotResponse>> {
    let key = id.trim().to_string();
    let snapshot = {
        let mut cfg = state.config.write();
        cfg.llm_sources.remove(&key);
        cfg.llm_providers
            .retain(|k, v| v.source_id.as_deref() != Some(key.as_str()) && k != &key);
        cfg.save(&state.config_path)
            .map_err(|e| ApiError::internal(format!("failed to save config: {e}")))?;
        LlmSnapshotResponse {
            sources: mask_llm_sources(&cfg.llm_sources),
            providers: mask_llm_providers(&cfg.llm_providers),
        }
    };
    Ok(Json(snapshot))
}

#[derive(Deserialize)]
struct ProbeLlmModelsRequest {
    api_style: ApiStyle,
    base_url: String,
    api_key: String,
    #[serde(default)]
    source_id: Option<String>,
}

async fn probe_llm_source_models(
    State(state): State<AppState>,
    Json(mut req): Json<ProbeLlmModelsRequest>,
) -> ApiResult<Json<ModelsListResponse>> {
    if req.base_url.trim().is_empty() {
        return Err(ApiError::bad_request("base_url is required"));
    }
    if is_masked_api_key(&req.api_key) {
        if let Some(sid) = req
            .source_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let cfg = state.config.read();
            if let Some(src) = cfg.llm_sources.get(sid) {
                req.api_key = src.api_key.clone();
            } else if let Some((_, inst)) = cfg
                .llm_providers
                .iter()
                .find(|(k, v)| v.source_id.as_deref() == Some(sid) || k.as_str() == sid)
            {
                req.api_key = inst.api_key.clone();
            }
        }
    }
    let client = LlmClient::new(LlmConfig {
        api_style: req.api_style,
        base_url: req.base_url,
        api_key: req.api_key,
        model: String::new(),
        source_id: None,
        capabilities: Default::default(),
        temperature: None,
        top_p: None,
        top_k: None,
    });
    let mut models = client
        .models()
        .await
        .map_err(|e| ApiError::bad_request(format!("获取模型列表失败: {e}")))?;
    models.sort();
    models.dedup();
    Ok(Json(ModelsListResponse { models }))
}

#[derive(Deserialize)]
struct UpsertLlmInstanceRequest {
    id: String,
    config: LlmConfig,
}

async fn upsert_llm_instance(
    State(state): State<AppState>,
    Json(mut req): Json<UpsertLlmInstanceRequest>,
) -> ApiResult<Json<BTreeMap<String, LlmConfig>>> {
    let key = req.id.trim().to_string();
    if key.is_empty() {
        return Err(ApiError::bad_request("instance id cannot be empty"));
    }
    if req.config.base_url.trim().is_empty() || req.config.model.trim().is_empty() {
        return Err(ApiError::bad_request("base_url and model are required"));
    }
    let snapshot = {
        let mut cfg = state.config.write();
        if is_masked_api_key(&req.config.api_key) {
            if let Some(prev) = cfg.llm_providers.get(&key) {
                req.config.api_key = prev.api_key.clone();
            } else if let Some(sid) = req.config.source_id.as_deref() {
                if let Some(src) = cfg.llm_sources.get(sid) {
                    req.config.api_key = src.api_key.clone();
                }
            }
        }
        cfg.llm_providers.insert(key, req.config);
        cfg.save(&state.config_path)
            .map_err(|e| ApiError::internal(format!("failed to save config: {e}")))?;
        mask_llm_providers(&cfg.llm_providers)
    };
    Ok(Json(snapshot))
}

#[derive(Deserialize)]
struct DeleteLlmInstanceRequest {
    id: String,
}

async fn delete_llm_instance(
    State(state): State<AppState>,
    Json(req): Json<DeleteLlmInstanceRequest>,
) -> ApiResult<Json<BTreeMap<String, LlmConfig>>> {
    let snapshot = {
        let mut cfg = state.config.write();
        cfg.llm_providers.remove(req.id.trim());
        cfg.save(&state.config_path)
            .map_err(|e| ApiError::internal(format!("failed to save config: {e}")))?;
        mask_llm_providers(&cfg.llm_providers)
    };
    Ok(Json(snapshot))
}

#[derive(Deserialize)]
struct TestLlmInstanceRequest {
    id: String,
}

#[derive(Serialize)]
struct TestLlmResponse {
    ok: bool,
    latency_ms: u64,
    detail: String,
}

async fn test_llm_instance(
    State(state): State<AppState>,
    Json(req): Json<TestLlmInstanceRequest>,
) -> ApiResult<Json<TestLlmResponse>> {
    let provider = state
        .config
        .read()
        .llm_providers
        .get(req.id.trim())
        .cloned()
        .ok_or_else(|| ApiError::not_found(format!("LLM model '{}' not found", req.id)))?;

    let started = std::time::Instant::now();
    let client = LlmClient::new(provider);
    let sample = BTreeMap::from([(1u64, "Hello".to_string())]);
    match client
        .translate(
            Language::En,
            Language::ZhHans,
            sample,
            Some(std::time::Duration::from_secs(20)),
        )
        .await
    {
        Ok(_) => Ok(Json(TestLlmResponse {
            ok: true,
            latency_ms: started.elapsed().as_millis() as u64,
            detail: format!("连接正常 ({} ms)", started.elapsed().as_millis()),
        })),
        Err(err) => Ok(Json(TestLlmResponse {
            ok: false,
            latency_ms: started.elapsed().as_millis() as u64,
            detail: err.to_string(),
        })),
    }
}

async fn list_llm_providers(State(state): State<AppState>) -> Json<BTreeMap<String, LlmConfig>> {
    Json(mask_llm_providers(&state.config.read().llm_providers))
}

async fn upsert_llm_provider(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(mut provider): Json<LlmConfig>,
) -> ApiResult<Json<BTreeMap<String, LlmConfig>>> {
    let key = name.trim().to_string();
    if key.is_empty() {
        return Err(ApiError::bad_request("provider name cannot be empty"));
    }
    if provider.base_url.trim().is_empty() || provider.model.trim().is_empty() {
        return Err(ApiError::bad_request("base_url and model are required"));
    }
    let snapshot = {
        let mut cfg = state.config.write();
        if is_masked_api_key(&provider.api_key) {
            if let Some(prev) = cfg.llm_providers.get(&key) {
                provider.api_key = prev.api_key.clone();
            }
        }
        cfg.llm_providers.insert(key, provider);
        cfg.save(&state.config_path)
            .map_err(|e| ApiError::internal(format!("failed to save config: {e}")))?;
        mask_llm_providers(&cfg.llm_providers)
    };
    Ok(Json(snapshot))
}

async fn delete_llm_provider(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<Json<BTreeMap<String, LlmConfig>>> {
    let snapshot = {
        let mut cfg = state.config.write();
        cfg.llm_providers.remove(name.trim());
        cfg.save(&state.config_path)
            .map_err(|e| ApiError::internal(format!("failed to save config: {e}")))?;
        mask_llm_providers(&cfg.llm_providers)
    };
    Ok(Json(snapshot))
}

#[derive(Serialize)]
struct ModelsListResponse {
    models: Vec<String>,
}

async fn fetch_llm_models(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<Json<ModelsListResponse>> {
    let provider = state
        .config
        .read()
        .llm_providers
        .get(name.trim())
        .cloned()
        .ok_or_else(|| ApiError::not_found(format!("LLM provider '{name}' not found")))?;
    let client = LlmClient::new(provider);
    let models = client
        .models()
        .await
        .map_err(|e| ApiError::bad_request(format!("failed to fetch models: {e}")))?;
    Ok(Json(ModelsListResponse { models }))
}

async fn list_asr_providers(
    State(state): State<AppState>,
) -> Json<BTreeMap<String, AsrProviderConfig>> {
    Json(mask_asr_providers(&state.config.read().asr_providers))
}

async fn upsert_asr_provider(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(mut provider): Json<AsrProviderConfig>,
) -> ApiResult<Json<BTreeMap<String, AsrProviderConfig>>> {
    let key = name.trim().to_string();
    if key.is_empty() {
        return Err(ApiError::bad_request("provider name cannot be empty"));
    }
    if provider.base_url.trim().is_empty() || provider.model.trim().is_empty() {
        return Err(ApiError::bad_request("base_url and model are required"));
    }
    let snapshot = {
        let mut cfg = state.config.write();
        if is_masked_api_key(&provider.api_key) {
            if let Some(prev) = cfg.asr_providers.get(&key) {
                provider.api_key = prev.api_key.clone();
            }
        }
        cfg.asr_providers.insert(key, provider);
        cfg.save(&state.config_path)
            .map_err(|e| ApiError::internal(format!("failed to save config: {e}")))?;
        mask_asr_providers(&cfg.asr_providers)
    };
    Ok(Json(snapshot))
}

async fn delete_asr_provider(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<Json<BTreeMap<String, AsrProviderConfig>>> {
    let snapshot = {
        let mut cfg = state.config.write();
        cfg.asr_providers.remove(name.trim());
        cfg.save(&state.config_path)
            .map_err(|e| ApiError::internal(format!("failed to save config: {e}")))?;
        mask_asr_providers(&cfg.asr_providers)
    };
    Ok(Json(snapshot))
}

#[derive(Serialize)]
struct ProviderTestResponse {
    ok: bool,
    detail: String,
}

async fn test_asr_provider(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<Json<ProviderTestResponse>> {
    let provider = state
        .config
        .read()
        .asr_providers
        .get(name.trim())
        .cloned()
        .ok_or_else(|| ApiError::not_found(format!("ASR provider '{name}' not found")))?;
    let url = format!("{}/models", provider.base_url.trim().trim_end_matches('/'));
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| ApiError::internal(e.to_string()))?;
    match client.get(&url).bearer_auth(&provider.api_key).send().await {
        Ok(resp) if resp.status().is_success() => Ok(Json(ProviderTestResponse {
            ok: true,
            detail: format!("Connected ({})", resp.status()),
        })),
        Ok(resp) => Ok(Json(ProviderTestResponse {
            ok: false,
            detail: format!("Endpoint returned HTTP {}", resp.status()),
        })),
        Err(err) => Ok(Json(ProviderTestResponse {
            ok: false,
            detail: format!("Connection error: {err}"),
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_api_key_preserves_empty_and_redacts_secrets() {
        assert_eq!(mask_api_key(""), "");
        assert_eq!(mask_api_key("   "), "");
        assert_eq!(mask_api_key("short"), "••••••••");
        assert!(is_masked_api_key(&mask_api_key("short")));
        let masked = mask_api_key("sk-proj-1234567890abcd");
        assert_eq!(masked, "sk-••••abcd");
        assert!(is_masked_api_key(&masked));
        assert!(!is_masked_api_key("sk-proj-1234567890abcd"));
    }
}
