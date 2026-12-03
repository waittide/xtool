//! Axum HTTP router for `/api/translate/*`.

use std::path::PathBuf;

use axum::extract::{Multipart, Path, Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use xtool_core::http::{ApiError, ApiResult};
use xtool_core::language::Language;
use xtool_core::subtitle_format::{SubtitleExportMode, SubtitleFormat};

use crate::manager::{CreateFromFilesInput, TranslateError, TranslateManager};
use crate::model::{CreateFromCuesRequest, ItemPage, ProjectConfig, ProjectSummary};

#[derive(Clone)]
pub struct TranslateHttpState {
    pub manager: TranslateManager,
    pub allow_local_paths: bool,
}

impl From<TranslateError> for ApiError {
    fn from(err: TranslateError) -> Self {
        match err {
            TranslateError::ProjectNotFound(_) | TranslateError::ItemNotFound { .. } => {
                ApiError::not_found(err.to_string())
            }
            TranslateError::AlreadyRunning(_) => ApiError::conflict(err.to_string()),
            TranslateError::BadInput(_) | TranslateError::ProviderNotFound(_) => {
                ApiError::bad_request(err.to_string())
            }
            other => ApiError::internal(other.to_string()),
        }
    }
}

pub fn router(state: TranslateHttpState) -> Router {
    Router::new()
        .route("/projects", get(list_projects))
        .route("/projects/upload", post(create_project_upload))
        .route("/projects/from-cues", post(create_project_from_cues))
        .route(
            "/projects/from-local-path",
            post(create_project_from_local_path),
        )
        .route("/projects/{id}", get(get_project).delete(delete_project))
        .route("/projects/{id}/config", patch(update_config))
        .route("/projects/{id}/start", post(start_project))
        .route("/projects/{id}/pause", post(pause_project))
        .route("/projects/{id}/retry-failed", post(retry_failed))
        .route(
            "/projects/{id}/items",
            get(query_items).patch(update_item_target),
        )
        .route("/projects/{id}/export", get(export_project))
        .with_state(state)
}

async fn list_projects(State(state): State<TranslateHttpState>) -> Json<Vec<ProjectSummary>> {
    Json(state.manager.list_projects())
}

async fn get_project(
    State(state): State<TranslateHttpState>,
    Path(id): Path<String>,
) -> ApiResult<Json<ProjectSummary>> {
    Ok(Json(state.manager.get_summary(&id)?))
}

async fn delete_project(
    State(state): State<TranslateHttpState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    state.manager.delete_project(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn create_project_upload(
    State(state): State<TranslateHttpState>,
    mut multipart: Multipart,
) -> ApiResult<(StatusCode, Json<ProjectSummary>)> {
    let mut name = String::new();
    let mut source_language = Language::En;
    let mut target_language = Language::ZhHans;
    let mut config = ProjectConfig::default();
    let mut files: Vec<(String, String)> = Vec::new();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::bad_request(format!("multipart error: {e}")))?
    {
        let field_name = field.name().unwrap_or("").to_string();
        if field_name == "files" || field_name == "file" {
            let fname = field
                .file_name()
                .map(str::to_string)
                .unwrap_or_else(|| format!("file-{}.txt", files.len() + 1));
            let bytes = field
                .bytes()
                .await
                .map_err(|e| ApiError::bad_request(format!("failed reading file: {e}")))?;
            let text = String::from_utf8_lossy(&bytes).into_owned();
            files.push((fname, text));
        } else {
            let val = field
                .text()
                .await
                .map_err(|e| ApiError::bad_request(format!("invalid form field: {e}")))?;
            match field_name.as_str() {
                "name" => name = val,
                "source_language" => {
                    if let Ok(lang) = serde_json::from_value(serde_json::Value::String(val)) {
                        source_language = lang;
                    }
                }
                "target_language" => {
                    if let Ok(lang) = serde_json::from_value(serde_json::Value::String(val)) {
                        target_language = lang;
                    }
                }
                "provider" => config.provider = val,
                "task_limit" => {
                    if let Ok(v) = val.parse() {
                        config.task_limit = v;
                    }
                }
                "retry_limit" => {
                    if let Ok(v) = val.parse() {
                        config.retry_limit = v;
                    }
                }
                "task_timeout_ms" => {
                    if let Ok(v) = val.parse() {
                        config.task_timeout_ms = v;
                    }
                }
                _ => {}
            }
        }
    }

    let summary = state.manager.create_from_files(CreateFromFilesInput {
        name,
        source_language,
        target_language,
        config,
        files,
    })?;
    Ok((StatusCode::CREATED, Json(summary)))
}

async fn create_project_from_cues(
    State(state): State<TranslateHttpState>,
    Json(req): Json<CreateFromCuesRequest>,
) -> ApiResult<(StatusCode, Json<ProjectSummary>)> {
    let summary = state.manager.create_from_cues(req)?;
    Ok((StatusCode::CREATED, Json(summary)))
}

#[derive(Deserialize)]
struct CreateFromLocalPathRequest {
    path: String,
    #[serde(default)]
    name: Option<String>,
    source_language: Language,
    target_language: Language,
    #[serde(default)]
    config: ProjectConfig,
}

async fn create_project_from_local_path(
    State(state): State<TranslateHttpState>,
    Json(req): Json<CreateFromLocalPathRequest>,
) -> ApiResult<(StatusCode, Json<ProjectSummary>)> {
    if !state.allow_local_paths {
        return Err(ApiError::forbidden(
            "local filesystem import is only available in desktop mode",
        ));
    }
    let summary = state.manager.create_from_local_path(
        &PathBuf::from(&req.path),
        req.name,
        req.source_language,
        req.target_language,
        req.config,
    )?;
    Ok((StatusCode::CREATED, Json(summary)))
}

#[derive(Deserialize)]
struct UpdateConfigRequest {
    config: ProjectConfig,
    #[serde(default)]
    source_language: Option<Language>,
    #[serde(default)]
    target_language: Option<Language>,
}

async fn update_config(
    State(state): State<TranslateHttpState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateConfigRequest>,
) -> ApiResult<Json<ProjectSummary>> {
    let summary = state
        .manager
        .update_config(&id, req.config, req.source_language, req.target_language)
        .await?;
    Ok(Json(summary))
}

async fn start_project(
    State(state): State<TranslateHttpState>,
    Path(id): Path<String>,
) -> ApiResult<Json<ProjectSummary>> {
    Ok(Json(state.manager.start(&id).await?))
}

#[derive(Serialize)]
struct PauseResponse {
    paused: bool,
}

async fn pause_project(
    State(state): State<TranslateHttpState>,
    Path(id): Path<String>,
) -> ApiResult<Json<PauseResponse>> {
    let paused = state.manager.pause(&id)?;
    Ok(Json(PauseResponse { paused }))
}

#[derive(Serialize)]
struct RetryResponse {
    requeued: usize,
}

async fn retry_failed(
    State(state): State<TranslateHttpState>,
    Path(id): Path<String>,
) -> ApiResult<Json<RetryResponse>> {
    let requeued = state.manager.retry_failed(&id).await?;
    Ok(Json(RetryResponse { requeued }))
}

#[derive(Deserialize)]
struct ItemsQuery {
    status: Option<String>,
    file: Option<String>,
    q: Option<String>,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_limit")]
    limit: usize,
}

fn default_limit() -> usize {
    100
}

async fn query_items(
    State(state): State<TranslateHttpState>,
    Path(id): Path<String>,
    Query(q): Query<ItemsQuery>,
) -> ApiResult<Json<ItemPage>> {
    let page = state
        .manager
        .query_items(&id, q.status, q.file, q.q, q.offset, q.limit)
        .await?;
    Ok(Json(page))
}

#[derive(Deserialize)]
struct UpdateItemTargetRequest {
    file: String,
    line: u64,
    target: String,
}

async fn update_item_target(
    State(state): State<TranslateHttpState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateItemTargetRequest>,
) -> ApiResult<StatusCode> {
    state
        .manager
        .update_target(&id, &req.file, req.line, req.target)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct ExportQuery {
    #[serde(default)]
    format: SubtitleFormat,
    #[serde(default)]
    mode: SubtitleExportMode,
}

async fn export_project(
    State(state): State<TranslateHttpState>,
    Path(id): Path<String>,
    Query(q): Query<ExportQuery>,
) -> ApiResult<Response> {
    let artifact = state.manager.export(&id, q.format, q.mode).await?;
    let mut res = (StatusCode::OK, artifact.bytes).into_response();
    let headers = res.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static(artifact.content_type),
    );
    let safe_disp = artifact.filename.replace('"', "_");
    if let Ok(val) = HeaderValue::from_str(&format!("attachment; filename=\"{safe_disp}\"")) {
        headers.insert(CONTENT_DISPOSITION, val);
    }
    Ok(res)
}
