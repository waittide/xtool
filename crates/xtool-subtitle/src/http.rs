//! Axum HTTP router for `/api/subtitle/*`.

use std::path::PathBuf;

use axum::extract::{Multipart, Path, Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use xtool_core::http::{ApiError, ApiResult};
use xtool_core::language::Language;
use xtool_core::subtitle_format::{SubtitleExportMode, SubtitleFormat};
use xtool_translate::ProjectSummary;

use crate::manager::{SubtitleError, SubtitleManager};
use crate::manifest::ModelInfoView;
use crate::media::serve_media_range;
use crate::model::{
    ExtractTrackRequest, OcrParams, SpeakerInfo, SubtitleProject, SubtitleProjectSummary,
    TranscribeParams, TranscriptSegment,
};

#[derive(Clone)]
pub struct SubtitleHttpState {
    pub manager: SubtitleManager,
    pub allow_local_paths: bool,
}

impl From<SubtitleError> for ApiError {
    fn from(err: SubtitleError) -> Self {
        match err {
            SubtitleError::ProjectNotFound(_) => ApiError::not_found(err.to_string()),
            SubtitleError::AlreadyRunning(_) => ApiError::conflict(err.to_string()),
            SubtitleError::BadInput(_) | SubtitleError::ProviderNotFound(_) => {
                ApiError::bad_request(err.to_string())
            }
            other => ApiError::internal(other.to_string()),
        }
    }
}

pub fn router(state: SubtitleHttpState) -> Router {
    Router::new()
        .route("/projects", get(list_projects))
        .route("/projects/upload", post(upload_project))
        .route("/projects/from-local-path", post(create_from_local_path))
        .route("/projects/{id}", get(get_project).delete(delete_project))
        .route("/projects/{id}/media", get(stream_media))
        .route("/projects/{id}/extract-track", post(extract_track))
        .route("/projects/{id}/ocr", post(start_ocr))
        .route("/projects/{id}/transcribe", post(start_transcribe))
        .route("/projects/{id}/cancel", post(cancel_transcribe))
        .route("/projects/{id}/segments", put(update_segments))
        .route("/projects/{id}/export", get(export_subtitle))
        .route("/projects/{id}/send-to-translate", post(send_to_translate))
        .route("/projects/{id}/sync-translate", post(sync_translate))
        .route("/models", get(list_models))
        .route("/models/{id}/download", post(start_model_download))
        .route("/models/{id}/cancel", post(cancel_model_download))
        .route("/models/{id}", delete(delete_cached_model))
        .with_state(state)
}

async fn list_projects(
    State(state): State<SubtitleHttpState>,
) -> Json<Vec<SubtitleProjectSummary>> {
    Json(state.manager.list_projects())
}

async fn get_project(
    State(state): State<SubtitleHttpState>,
    Path(id): Path<String>,
) -> ApiResult<Json<SubtitleProject>> {
    Ok(Json(state.manager.get_project(&id)?))
}

async fn delete_project(
    State(state): State<SubtitleHttpState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    state.manager.delete_project(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn upload_project(
    State(state): State<SubtitleHttpState>,
    mut multipart: Multipart,
) -> ApiResult<(StatusCode, Json<SubtitleProject>)> {
    let mut name: Option<String> = None;
    let mut uploaded: Option<(String, String, PathBuf)> = None;

    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::bad_request(format!("multipart error: {e}")))?
    {
        let field_name = field.name().unwrap_or("").to_string();
        if field_name == "file" {
            let raw_name = field
                .file_name()
                .map(str::to_string)
                .unwrap_or_else(|| "media.mp4".to_string());
            let (id, safe_name, dest) = state.manager.prepare_upload_target(&raw_name)?;
            let mut file = tokio::fs::File::create(&dest)
                .await
                .map_err(|e| ApiError::internal(format!("failed creating upload file: {e}")))?;
            while let Some(chunk) = field
                .chunk()
                .await
                .map_err(|e| ApiError::bad_request(format!("upload stream error: {e}")))?
            {
                file.write_all(&chunk)
                    .await
                    .map_err(|e| ApiError::internal(format!("failed writing upload chunk: {e}")))?;
            }
            file.flush()
                .await
                .map_err(|e| ApiError::internal(format!("failed flushing upload file: {e}")))?;
            uploaded = Some((id, safe_name, dest));
        } else if field_name == "name" {
            name = Some(
                field
                    .text()
                    .await
                    .map_err(|e| ApiError::bad_request(format!("invalid name field: {e}")))?,
            );
        }
    }

    let (id, safe_name, dest) =
        uploaded.ok_or_else(|| ApiError::bad_request("missing 'file' upload field"))?;
    let project = state
        .manager
        .register_uploaded_project(id, name, safe_name, dest)
        .await?;
    Ok((StatusCode::CREATED, Json(project)))
}

#[derive(Deserialize)]
struct LocalPathRequest {
    path: String,
    #[serde(default)]
    name: Option<String>,
}

async fn create_from_local_path(
    State(state): State<SubtitleHttpState>,
    Json(req): Json<LocalPathRequest>,
) -> ApiResult<(StatusCode, Json<SubtitleProject>)> {
    if !state.allow_local_paths {
        return Err(ApiError::forbidden(
            "local filesystem import is only available in desktop mode",
        ));
    }
    let project = state
        .manager
        .create_from_local_path(&PathBuf::from(&req.path), req.name)
        .await?;
    Ok((StatusCode::CREATED, Json(project)))
}

async fn stream_media(
    State(state): State<SubtitleHttpState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let media_path = state.manager.project_media_path(&id)?;
    Ok(serve_media_range(&media_path, &headers).await)
}

async fn extract_track(
    State(state): State<SubtitleHttpState>,
    Path(id): Path<String>,
    Json(req): Json<ExtractTrackRequest>,
) -> ApiResult<Json<SubtitleProject>> {
    Ok(Json(state.manager.extract_embedded_track(&id, req).await?))
}

async fn start_ocr(
    State(state): State<SubtitleHttpState>,
    Path(id): Path<String>,
    Json(params): Json<OcrParams>,
) -> ApiResult<Json<SubtitleProjectSummary>> {
    Ok(Json(state.manager.start_ocr(&id, params)?))
}

async fn start_transcribe(
    State(state): State<SubtitleHttpState>,
    Path(id): Path<String>,
    Json(params): Json<TranscribeParams>,
) -> ApiResult<Json<SubtitleProjectSummary>> {
    Ok(Json(state.manager.start_transcription(&id, params)?))
}

#[derive(Serialize)]
struct CancelResponse {
    cancelled: bool,
}

async fn cancel_transcribe(
    State(state): State<SubtitleHttpState>,
    Path(id): Path<String>,
) -> ApiResult<Json<CancelResponse>> {
    let cancelled = state.manager.cancel_transcription(&id)?;
    Ok(Json(CancelResponse { cancelled }))
}

#[derive(Deserialize)]
struct UpdateSegmentsRequest {
    segments: Vec<TranscriptSegment>,
    #[serde(default)]
    speakers: Option<Vec<SpeakerInfo>>,
}

async fn update_segments(
    State(state): State<SubtitleHttpState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateSegmentsRequest>,
) -> ApiResult<Json<SubtitleProject>> {
    let proj = state
        .manager
        .update_segments(&id, req.segments, req.speakers)?;
    Ok(Json(proj))
}

#[derive(Deserialize)]
struct ExportQuery {
    #[serde(default)]
    format: SubtitleFormat,
    #[serde(default)]
    mode: SubtitleExportMode,
}

async fn export_subtitle(
    State(state): State<SubtitleHttpState>,
    Path(id): Path<String>,
    Query(q): Query<ExportQuery>,
) -> ApiResult<Response> {
    let art = state.manager.export(&id, q.format, q.mode)?;
    let mut res = (StatusCode::OK, art.bytes).into_response();
    let headers = res.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(art.content_type));
    let safe_disp = art.filename.replace('"', "_");
    if let Ok(val) = HeaderValue::from_str(&format!("attachment; filename=\"{safe_disp}\"")) {
        headers.insert(CONTENT_DISPOSITION, val);
    }
    Ok(res)
}

#[derive(Deserialize)]
struct SendToTranslateRequest {
    #[serde(default)]
    source_language: Option<Language>,
    target_language: Language,
    provider: String,
}

async fn send_to_translate(
    State(state): State<SubtitleHttpState>,
    Path(id): Path<String>,
    Json(req): Json<SendToTranslateRequest>,
) -> ApiResult<(StatusCode, Json<ProjectSummary>)> {
    let summary = state.manager.send_to_translate(
        &id,
        req.source_language,
        req.target_language,
        req.provider,
    )?;
    Ok((StatusCode::CREATED, Json(summary)))
}

async fn sync_translate(
    State(state): State<SubtitleHttpState>,
    Path(id): Path<String>,
) -> ApiResult<Json<SubtitleProject>> {
    Ok(Json(state.manager.sync_from_translate(&id).await?))
}

#[derive(Serialize)]
struct ModelsListResponse {
    local_asr_enabled: bool,
    local_ocr_enabled: bool,
    models: Vec<ModelInfoView>,
}

async fn list_models(State(state): State<SubtitleHttpState>) -> Json<ModelsListResponse> {
    Json(ModelsListResponse {
        local_asr_enabled: crate::HAS_LOCAL_ASR,
        local_ocr_enabled: crate::HAS_LOCAL_OCR,
        models: state.manager.list_models(),
    })
}

async fn start_model_download(
    State(state): State<SubtitleHttpState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    state.manager.start_model_download(id)?;
    Ok(StatusCode::ACCEPTED)
}

async fn cancel_model_download(
    State(state): State<SubtitleHttpState>,
    Path(id): Path<String>,
) -> Json<CancelResponse> {
    Json(CancelResponse {
        cancelled: state.manager.cancel_model_download(&id),
    })
}

#[derive(Serialize)]
struct DeleteModelResponse {
    deleted: bool,
}

async fn delete_cached_model(
    State(state): State<SubtitleHttpState>,
    Path(id): Path<String>,
) -> ApiResult<Json<DeleteModelResponse>> {
    let deleted = state.manager.delete_cached_model(&id)?;
    Ok(Json(DeleteModelResponse { deleted }))
}
