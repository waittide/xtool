//! Manager owning subtitle projects, transcription workers, model downloads, and Translate handoff.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use parking_lot::{Mutex, RwLock};
use thiserror::Error;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use xtool_core::config::AppConfig;
use xtool_core::http::EventBus;
use xtool_core::language::Language;
use xtool_core::subtitle_format::{
    SubtitleExportMode, SubtitleFormat, export_subtitles, parse_subtitle_by_ext,
};
use xtool_core::workspace::{WorkspaceError, WorkspaceManager};
use xtool_translate::{CreateFromCuesRequest, ProjectSummary, TranslateError, TranslateManager};

use crate::local_asr::transcribe_local;
use crate::manifest::{ModelInfoView, delete_model, download_model, list_models};
use crate::media::{extract_text_subtitle_track, probe_media};
use crate::model::{
    AsrBackendKind, ExtractTrackRequest, OcrBackendKind, OcrParams, SpeakerInfo,
    SubtitlePersistError, SubtitleProject, SubtitleProjectSummary, SubtitleTrackKind,
    TranscribeJobStatus, TranscribeParams, TranscriptSegment,
};
use crate::ocr::run_subtitle_ocr;
use crate::remote_asr::transcribe_cloud;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Error)]
pub enum SubtitleError {
    #[error("subtitle project not found: {0}")]
    ProjectNotFound(String),
    #[error("project is already transcribing: {0}")]
    AlreadyRunning(String),
    #[error("ASR provider not configured: {0}")]
    ProviderNotFound(String),
    #[error("invalid input: {0}")]
    BadInput(String),
    #[error("workspace error: {0}")]
    Workspace(#[from] WorkspaceError),
    #[error("persistence error: {0}")]
    Persist(#[from] SubtitlePersistError),
    #[error("translate handoff error: {0}")]
    Translate(#[from] TranslateError),
    #[error("IO error at {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

pub struct ExportedSubtitle {
    pub filename: String,
    pub content_type: &'static str,
    pub bytes: Vec<u8>,
}

#[derive(Clone)]
pub struct SubtitleManager {
    config: Arc<RwLock<AppConfig>>,
    workspace: WorkspaceManager,
    models_dir: PathBuf,
    ffmpeg_bin: String,
    events: EventBus,
    translate: TranslateManager,
    projects: Arc<RwLock<BTreeMap<String, SubtitleProject>>>,
    running_jobs: Arc<Mutex<BTreeMap<String, CancellationToken>>>,
    model_downloads: Arc<Mutex<BTreeMap<String, CancellationToken>>>,
}

impl SubtitleManager {
    pub fn new(
        data_dir: &Path,
        ffmpeg_bin: String,
        config: Arc<RwLock<AppConfig>>,
        workspace: WorkspaceManager,
        events: EventBus,
        translate: TranslateManager,
    ) -> Result<Self, SubtitleError> {
        let models_dir = data_dir.join("models");
        std::fs::create_dir_all(&models_dir).map_err(|source| SubtitleError::Io {
            path: models_dir.clone(),
            source,
        })?;
        let mgr = Self {
            config,
            workspace,
            models_dir,
            ffmpeg_bin,
            events,
            translate,
            projects: Arc::new(RwLock::new(BTreeMap::new())),
            running_jobs: Arc::new(Mutex::new(BTreeMap::new())),
            model_downloads: Arc::new(Mutex::new(BTreeMap::new())),
        };
        mgr.load_existing()?;
        Ok(mgr)
    }

    fn load_existing(&self) -> Result<(), SubtitleError> {
        let tool_dir = self.workspace.tool_dir("subtitle")?;
        let entries = std::fs::read_dir(&tool_dir).map_err(|source| SubtitleError::Io {
            path: tool_dir.clone(),
            source,
        })?;
        let mut map = self.projects.write();
        for entry in entries.flatten() {
            let path = entry.path().join("project.json");
            if !path.is_file() {
                continue;
            }
            match SubtitleProject::load(&path) {
                Ok(proj) => {
                    map.insert(proj.id.clone(), proj);
                }
                Err(err) => {
                    tracing::warn!(path = %path.display(), error = %err, "skipping corrupt subtitle project");
                }
            }
        }
        Ok(())
    }

    pub fn list_projects(&self) -> Vec<SubtitleProjectSummary> {
        let mut list: Vec<_> = self
            .projects
            .read()
            .values()
            .map(SubtitleProject::summary)
            .collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.updated_at_ms));
        list
    }

    pub fn get_project(&self, id: &str) -> Result<SubtitleProject, SubtitleError> {
        self.projects
            .read()
            .get(id)
            .cloned()
            .ok_or_else(|| SubtitleError::ProjectNotFound(id.to_string()))
    }

    pub fn project_media_path(&self, id: &str) -> Result<PathBuf, SubtitleError> {
        let proj = self.get_project(id)?;
        let rel = proj
            .media_file
            .ok_or_else(|| SubtitleError::BadInput("project has no media file".into()))?;
        let dir = self.workspace.item_dir("subtitle", id)?;
        Ok(WorkspaceManager::resolve_inside(&dir, &rel)?)
    }

    /// Create a new subtitle project from a media file already written to `media_dest` inside
    /// `workspaces/subtitle/<id>/`, OR from an imported subtitle file (`.srt`/`.vtt`/`.ass`).
    pub async fn register_uploaded_project(
        &self,
        id: String,
        name: Option<String>,
        filename: String,
        saved_path: PathBuf,
    ) -> Result<SubtitleProject, SubtitleError> {
        let ext = Path::new(&filename)
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();

        let dir = self.workspace.item_dir("subtitle", &id)?;
        let save_path = dir.join("project.json");
        let display_name = name
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                Path::new(&filename)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "Untitled Subtitle".into());

        let now = now_ms();
        let is_subtitle_file = matches!(ext.as_str(), "srt" | "vtt" | "ass" | "ssa");

        let mut project = if is_subtitle_file {
            let content = tokio::fs::read_to_string(&saved_path)
                .await
                .map_err(|source| SubtitleError::Io {
                    path: saved_path.clone(),
                    source,
                })?;
            let cues = parse_subtitle_by_ext(&ext, &content).unwrap_or_default();
            let segments: Vec<TranscriptSegment> = cues
                .into_iter()
                .map(|c| TranscriptSegment {
                    id: c.index,
                    start_ms: c.start_ms,
                    end_ms: c.end_ms,
                    text: c.text,
                    translation: c.translation,
                    speaker_id: c.speaker,
                    words: Vec::new(),
                })
                .collect();
            SubtitleProject {
                save_path,
                id: id.clone(),
                name: display_name,
                media: None,
                media_file: None,
                status: TranscribeJobStatus::Completed,
                progress: 100,
                stage_label: Some("Imported subtitle file".into()),
                error_message: None,
                detected_language: None,
                last_params: TranscribeParams::default(),
                speakers: Vec::new(),
                segments,
                linked_translate_project_id: None,
                created_at_ms: now,
                updated_at_ms: now,
            }
        } else {
            let media_meta = probe_media(&self.ffmpeg_bin, &saved_path, &filename).await;
            let rel_name = saved_path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| filename.clone());
            SubtitleProject {
                save_path,
                id: id.clone(),
                name: display_name,
                media: Some(media_meta),
                media_file: Some(rel_name),
                status: TranscribeJobStatus::Idle,
                progress: 0,
                stage_label: None,
                error_message: None,
                detected_language: None,
                last_params: TranscribeParams::default(),
                speakers: Vec::new(),
                segments: Vec::new(),
                linked_translate_project_id: None,
                created_at_ms: now,
                updated_at_ms: now,
            }
        };

        project.ensure_speakers_from_segments();
        project.save()?;
        self.projects.write().insert(id, project.clone());
        Ok(project)
    }

    /// Allocate a fresh workspace item directory and target path for streaming a media upload.
    pub fn prepare_upload_target(
        &self,
        raw_filename: &str,
    ) -> Result<(String, String, PathBuf), SubtitleError> {
        let id = Uuid::now_v7().to_string();
        let safe_name = WorkspaceManager::sanitize_filename(raw_filename);
        let dir = self.workspace.item_dir("subtitle", &id)?;
        let dest = WorkspaceManager::resolve_inside(&dir, &safe_name)?;
        Ok((id, safe_name, dest))
    }

    /// Desktop mode: copy or import a local media/subtitle file directly into the workspace.
    pub async fn create_from_local_path(
        &self,
        local_path: &Path,
        name: Option<String>,
    ) -> Result<SubtitleProject, SubtitleError> {
        if !local_path.is_file() {
            return Err(SubtitleError::BadInput(format!(
                "file does not exist: {}",
                local_path.display()
            )));
        }
        let raw_name = local_path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "media.mp4".into());
        let (id, safe_name, dest) = self.prepare_upload_target(&raw_name)?;
        tokio::fs::copy(local_path, &dest)
            .await
            .map_err(|source| SubtitleError::Io {
                path: dest.clone(),
                source,
            })?;
        self.register_uploaded_project(id, name, safe_name, dest)
            .await
    }

    pub fn start_transcription(
        &self,
        id: &str,
        params: TranscribeParams,
    ) -> Result<SubtitleProjectSummary, SubtitleError> {
        let media_path = self.project_media_path(id)?;
        let work_dir = self.workspace.item_dir("subtitle", id)?;

        let cloud_provider = if params.backend == AsrBackendKind::Cloud {
            let name = params.asr_provider.trim();
            if name.is_empty() {
                return Err(SubtitleError::BadInput(
                    "select a Cloud ASR provider or switch to Local ASR".into(),
                ));
            }
            let cfg = self
                .config
                .read()
                .asr_providers
                .get(name)
                .cloned()
                .ok_or_else(|| SubtitleError::ProviderNotFound(name.to_string()))?;
            Some(cfg)
        } else {
            None
        };

        let cancel = {
            let mut running = self.running_jobs.lock();
            if running.contains_key(id) {
                return Err(SubtitleError::AlreadyRunning(id.to_string()));
            }
            let token = CancellationToken::new();
            running.insert(id.to_string(), token.clone());
            token
        };

        let summary = {
            let mut map = self.projects.write();
            let proj = map
                .get_mut(id)
                .ok_or_else(|| SubtitleError::ProjectNotFound(id.to_string()))?;
            proj.status = TranscribeJobStatus::Preparing;
            proj.progress = 2;
            proj.stage_label = Some("Starting transcription".into());
            proj.error_message = None;
            proj.last_params = params.clone();
            proj.updated_at_ms = now_ms();
            proj.save()?;
            proj.summary()
        };

        let proj_id = id.to_string();
        let mgr = self.clone();
        tokio::spawn(async move {
            let result = match params.backend {
                AsrBackendKind::Cloud => {
                    let provider = cloud_provider.expect("validated above");
                    transcribe_cloud(
                        &proj_id,
                        &provider,
                        &mgr.ffmpeg_bin,
                        &media_path,
                        &work_dir,
                        &params,
                        &mgr.events,
                        &cancel,
                    )
                    .await
                }
                AsrBackendKind::Local => {
                    transcribe_local(
                        &proj_id,
                        &mgr.ffmpeg_bin,
                        &mgr.models_dir,
                        &media_path,
                        &work_dir,
                        &params,
                        &mgr.events,
                        &cancel,
                    )
                    .await
                }
            };

            mgr.running_jobs.lock().remove(&proj_id);

            let final_summary = {
                let mut map = mgr.projects.write();
                if let Some(proj) = map.get_mut(&proj_id) {
                    match result {
                        Ok(out) => {
                            proj.status = TranscribeJobStatus::Completed;
                            proj.progress = 100;
                            proj.stage_label = Some("Completed".into());
                            proj.error_message = None;
                            proj.detected_language = out.detected_language;
                            proj.segments = out.segments;
                            proj.speakers.clear();
                            proj.ensure_speakers_from_segments();
                        }
                        Err(err) if cancel.is_cancelled() || err == "cancelled" => {
                            proj.status = TranscribeJobStatus::Cancelled;
                            proj.stage_label = Some("Cancelled".into());
                            proj.error_message = None;
                        }
                        Err(err) => {
                            proj.status = TranscribeJobStatus::Failed;
                            proj.stage_label = Some("Failed".into());
                            proj.error_message = Some(err);
                        }
                    }
                    proj.updated_at_ms = now_ms();
                    let _ = proj.save();
                    Some(proj.summary())
                } else {
                    None
                }
            };

            if let Some(sum) = final_summary {
                mgr.events.emit(
                    "subtitle",
                    "completed",
                    serde_json::json!({ "project_id": proj_id, "summary": sum }),
                );
            }
        });

        Ok(summary)
    }

    pub fn cancel_transcription(&self, id: &str) -> Result<bool, SubtitleError> {
        let _ = self.get_project(id)?;
        if let Some(token) = self.running_jobs.lock().get(id) {
            token.cancel();
            return Ok(true);
        }
        Ok(false)
    }

    /// Extract an embedded text subtitle track (SRT / ASS / VTT / mov_text) directly via ffmpeg
    /// without running ASR, writing either to `source` or timestamp-aligned `translation`.
    pub async fn extract_embedded_track(
        &self,
        id: &str,
        req: ExtractTrackRequest,
    ) -> Result<SubtitleProject, SubtitleError> {
        let media_path = self.project_media_path(id)?;
        let track = {
            let proj = self.get_project(id)?;
            proj.media
                .as_ref()
                .and_then(|m| {
                    m.subtitle_tracks
                        .iter()
                        .find(|t| t.stream_index == req.stream_index)
                        .cloned()
                })
                .ok_or_else(|| {
                    SubtitleError::BadInput(format!(
                        "embedded subtitle track #{} not found",
                        req.stream_index
                    ))
                })?
        };

        if track.kind == SubtitleTrackKind::Bitmap {
            return Err(SubtitleError::BadInput(format!(
                "轨道 #{} ({}) 为图形字幕，请使用「字幕 OCR」进行识别",
                track.stream_index, track.codec_name
            )));
        }

        let srt = extract_text_subtitle_track(&self.ffmpeg_bin, &media_path, track.stream_index)
            .await
            .map_err(SubtitleError::BadInput)?;
        let cues = parse_subtitle_by_ext("srt", &srt).unwrap_or_default();
        if cues.is_empty() {
            return Err(SubtitleError::BadInput(
                "所选内封字幕轨未解析出有效字幕条目".into(),
            ));
        }

        let mut map = self.projects.write();
        let proj = map
            .get_mut(id)
            .ok_or_else(|| SubtitleError::ProjectNotFound(id.to_string()))?;
        proj.apply_subtitle_cues(cues, req.target);
        if proj.detected_language.is_none() {
            proj.detected_language = track.language.clone();
        }
        proj.status = TranscribeJobStatus::Completed;
        proj.progress = 100;
        proj.stage_label = Some("已提取内封字幕".into());
        proj.error_message = None;
        proj.updated_at_ms = now_ms();
        proj.save()?;
        Ok(proj.clone())
    }

    /// Launch an asynchronous OCR job for embedded bitmap subtitles (PGS/VobSub) or hardsubs.
    pub fn start_ocr(
        &self,
        id: &str,
        params: OcrParams,
    ) -> Result<SubtitleProjectSummary, SubtitleError> {
        let media_path = self.project_media_path(id)?;
        let media_meta = self.get_project(id)?.media;
        let work_dir = self.workspace.item_dir("subtitle", id)?;

        let llm_config = if params.backend == OcrBackendKind::Remote {
            let name = params.llm_provider.trim();
            if name.is_empty() {
                return Err(SubtitleError::BadInput(
                    "请选择远程视觉 LLM Provider，或切换为本地 OCR".into(),
                ));
            }
            let cfg = self
                .config
                .read()
                .llm_providers
                .get(name)
                .cloned()
                .ok_or_else(|| SubtitleError::ProviderNotFound(name.to_string()))?;
            Some(cfg)
        } else {
            None
        };

        let cancel = {
            let mut running = self.running_jobs.lock();
            if running.contains_key(id) {
                return Err(SubtitleError::AlreadyRunning(id.to_string()));
            }
            let token = CancellationToken::new();
            running.insert(id.to_string(), token.clone());
            token
        };

        let summary = {
            let mut map = self.projects.write();
            let proj = map
                .get_mut(id)
                .ok_or_else(|| SubtitleError::ProjectNotFound(id.to_string()))?;
            proj.status = TranscribeJobStatus::Preparing;
            proj.progress = 2;
            proj.stage_label = Some("启动字幕 OCR".into());
            proj.error_message = None;
            proj.updated_at_ms = now_ms();
            proj.save()?;
            proj.summary()
        };

        let proj_id = id.to_string();
        let mgr = self.clone();
        tokio::spawn(async move {
            let res = run_subtitle_ocr(
                &proj_id,
                &mgr.ffmpeg_bin,
                &mgr.models_dir,
                &media_path,
                media_meta.as_ref(),
                &work_dir,
                &params,
                llm_config,
                &mgr.events,
                &cancel,
            )
            .await;

            mgr.running_jobs.lock().remove(&proj_id);

            let final_summary = {
                let mut map = mgr.projects.write();
                if let Some(proj) = map.get_mut(&proj_id) {
                    match res {
                        Ok(cues) => {
                            let count = cues.len();
                            proj.apply_subtitle_cues(cues, params.target);
                            proj.status = TranscribeJobStatus::Completed;
                            proj.progress = 100;
                            proj.stage_label = Some(format!("OCR 完成（{count} 条）"));
                            proj.error_message = None;
                        }
                        Err(err) if cancel.is_cancelled() => {
                            proj.status = TranscribeJobStatus::Cancelled;
                            proj.stage_label = Some("OCR 已取消".into());
                            proj.error_message = Some(err);
                        }
                        Err(err) => {
                            proj.status = TranscribeJobStatus::Failed;
                            proj.stage_label = Some("OCR 失败".into());
                            proj.error_message = Some(err);
                        }
                    }
                    proj.updated_at_ms = now_ms();
                    let _ = proj.save();
                    Some(proj.summary())
                } else {
                    None
                }
            };

            if let Some(sum) = final_summary {
                mgr.events.emit(
                    "subtitle",
                    "progress",
                    serde_json::json!({
                        "project_id": proj_id,
                        "status": sum.status,
                        "progress": sum.progress,
                        "stage_label": sum.stage_label,
                        "error_message": sum.error_message,
                        "summary": sum,
                    }),
                );
            }
        });

        Ok(summary)
    }

    pub fn update_segments(
        &self,
        id: &str,
        segments: Vec<TranscriptSegment>,
        speakers: Option<Vec<SpeakerInfo>>,
    ) -> Result<SubtitleProject, SubtitleError> {
        let mut map = self.projects.write();
        let proj = map
            .get_mut(id)
            .ok_or_else(|| SubtitleError::ProjectNotFound(id.to_string()))?;
        proj.segments = segments
            .into_iter()
            .enumerate()
            .map(|(i, mut s)| {
                s.id = i as u64 + 1;
                s
            })
            .collect();
        if let Some(sp) = speakers {
            proj.speakers = sp;
        }
        proj.ensure_speakers_from_segments();
        proj.updated_at_ms = now_ms();
        proj.save()?;
        Ok(proj.clone())
    }

    pub fn export(
        &self,
        id: &str,
        format: SubtitleFormat,
        mode: SubtitleExportMode,
    ) -> Result<ExportedSubtitle, SubtitleError> {
        let proj = self.get_project(id)?;
        let cues = proj.to_subtitle_cues();
        let text = export_subtitles(&cues, format, mode, Some(&proj.name));
        let stem = WorkspaceManager::sanitize_filename(&proj.name);
        Ok(ExportedSubtitle {
            filename: format!("{stem}.{}", format.extension()),
            content_type: format.content_type(),
            bytes: text.into_bytes(),
        })
    }

    /// Create a linked `xtool-translate` subtitle project from this project's segments.
    pub fn send_to_translate(
        &self,
        id: &str,
        source_language: Option<Language>,
        target_language: Language,
        provider: String,
    ) -> Result<ProjectSummary, SubtitleError> {
        let (name, cues, detected) = {
            let proj = self.get_project(id)?;
            if proj.segments.is_empty() {
                return Err(SubtitleError::BadInput(
                    "project has no subtitle segments to translate".into(),
                ));
            }
            (
                proj.name.clone(),
                proj.to_subtitle_cues(),
                proj.detected_language.clone(),
            )
        };
        let src_lang = source_language.unwrap_or_else(|| {
            detected
                .as_deref()
                .map(Language::from_asr_code)
                .unwrap_or(Language::En)
        });
        let created = self.translate.create_from_cues(CreateFromCuesRequest {
            name,
            source_language: src_lang,
            target_language,
            provider,
            cues,
            task_limit: None,
            retry_limit: None,
            task_timeout_ms: None,
        })?;

        let mut map = self.projects.write();
        if let Some(proj) = map.get_mut(id) {
            proj.linked_translate_project_id = Some(created.id.clone());
            proj.updated_at_ms = now_ms();
            proj.save()?;
        }
        Ok(created)
    }

    /// Pull translated lines from the linked `xtool-translate` project back into this subtitle project.
    pub async fn sync_from_translate(&self, id: &str) -> Result<SubtitleProject, SubtitleError> {
        let linked_id = {
            let proj = self.get_project(id)?;
            proj.linked_translate_project_id.ok_or_else(|| {
                SubtitleError::BadInput("no linked translation project for this subtitle".into())
            })?
        };
        let page = self
            .translate
            .query_items(&linked_id, None, None, None, 0, 50_000)
            .await?;

        let mut by_line = BTreeMap::new();
        for item in page.items {
            if let Some(tgt) = item.target {
                by_line.insert(item.line, tgt);
            }
        }

        let mut map = self.projects.write();
        let proj = map
            .get_mut(id)
            .ok_or_else(|| SubtitleError::ProjectNotFound(id.to_string()))?;
        for (idx, seg) in proj.segments.iter_mut().enumerate() {
            let line_no = idx as u64 + 1;
            if let Some(tgt) = by_line.get(&line_no) {
                seg.translation = Some(tgt.clone());
            }
        }
        proj.updated_at_ms = now_ms();
        proj.save()?;
        Ok(proj.clone())
    }

    pub fn delete_project(&self, id: &str) -> Result<(), SubtitleError> {
        if let Some(token) = self.running_jobs.lock().remove(id) {
            token.cancel();
        }
        let removed = self.projects.write().remove(id);
        if removed.is_none() {
            return Err(SubtitleError::ProjectNotFound(id.to_string()));
        }
        self.workspace.remove_item("subtitle", id)?;
        Ok(())
    }

    // ---- Model Catalog & Cache Management ----

    pub fn list_models(&self) -> Vec<ModelInfoView> {
        list_models(&self.models_dir)
    }

    pub fn start_model_download(&self, model_id: String) -> Result<(), SubtitleError> {
        let cancel = {
            let mut active = self.model_downloads.lock();
            if active.contains_key(&model_id) {
                return Err(SubtitleError::AlreadyRunning(format!(
                    "model '{model_id}' is already downloading"
                )));
            }
            let token = CancellationToken::new();
            active.insert(model_id.clone(), token.clone());
            token
        };

        let cache_dir = self.models_dir.clone();
        let events = self.events.clone();
        let downloads = Arc::clone(&self.model_downloads);
        tokio::spawn(async move {
            let res = download_model(cache_dir, model_id.clone(), events.clone(), cancel).await;
            downloads.lock().remove(&model_id);
            if let Err(err) = res {
                events.emit(
                    "subtitle",
                    "model_download",
                    serde_json::json!({
                        "model_id": model_id,
                        "status": "failed",
                        "error": err,
                    }),
                );
            }
        });
        Ok(())
    }

    pub fn cancel_model_download(&self, model_id: &str) -> bool {
        if let Some(token) = self.model_downloads.lock().get(model_id) {
            token.cancel();
            return true;
        }
        false
    }

    pub fn delete_cached_model(&self, model_id: &str) -> Result<bool, SubtitleError> {
        delete_model(&self.models_dir, model_id).map_err(|source| SubtitleError::Io {
            path: self.models_dir.clone(),
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn import_srt_edit_send_to_translate_sync_and_export_ass() {
        let dir = tempfile::tempdir().unwrap();
        let ws = WorkspaceManager::new(dir.path()).unwrap();
        let cfg = Arc::new(RwLock::new(AppConfig::default()));
        let events = EventBus::default();
        let tr = TranslateManager::new(Arc::clone(&cfg), ws.clone(), events.clone()).unwrap();
        let sub =
            SubtitleManager::new(dir.path(), "ffmpeg".into(), cfg, ws, events, tr.clone()).unwrap();

        let (id, safe, dest) = sub.prepare_upload_target("sample.srt").unwrap();
        std::fs::write(&dest, "1\n00:00:01,000 --> 00:00:03,000\nHello world\n").unwrap();
        let proj = sub
            .register_uploaded_project(id, Some("Sample".into()), safe, dest)
            .await
            .unwrap();
        assert_eq!(proj.segments.len(), 1);

        let tr_proj = sub
            .send_to_translate(
                &proj.id,
                Some(Language::En),
                Language::ZhHans,
                "openai".into(),
            )
            .unwrap();
        tr.update_target(&tr_proj.id, &tr_proj.files[0], 1, "你好世界".into())
            .await
            .unwrap();

        let synced = sub.sync_from_translate(&proj.id).await.unwrap();
        assert_eq!(synced.segments[0].translation.as_deref(), Some("你好世界"));

        let ass = sub
            .export(
                &proj.id,
                SubtitleFormat::Ass,
                SubtitleExportMode::SourceThenTarget,
            )
            .unwrap();
        let text = String::from_utf8(ass.bytes).unwrap();
        assert!(text.contains(r"Hello world\N{\rSecondary}你好世界"));
    }
}
