//! High-level manager owning translation project actors, LLM client cache, and running jobs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};
use thiserror::Error;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use walkdir::WalkDir;
use xtool_core::config::AppConfig;
use xtool_core::http::EventBus;
use xtool_core::language::Language;
use xtool_core::llm::{LlmClient, LlmConfig, LlmUsage};
use xtool_core::subtitle_format::{SubtitleExportMode, SubtitleFormat, parse_subtitle_by_ext};
use xtool_core::workspace::{WorkspaceError, WorkspaceManager};

use crate::actor::{ProjectHandle, now_ms};
use crate::engine;
use crate::export::{ExportArtifact, build_export_artifact};
use crate::model::{
    CreateFromCuesRequest, CueMeta, ItemMap, ItemPage, Project, ProjectConfig, ProjectInfo,
    ProjectKind, ProjectPersistError, ProjectSummary, RunStatus, WaitingItem,
};

#[derive(Debug, Error)]
pub enum TranslateError {
    #[error("LLM provider not configured: {0}")]
    ProviderNotFound(String),
    #[error("project not found: {0}")]
    ProjectNotFound(String),
    #[error("project is already running: {0}")]
    AlreadyRunning(String),
    #[error("item not found: {file}:{line}")]
    ItemNotFound { file: String, line: u64 },
    #[error("invalid input: {0}")]
    BadInput(String),
    #[error("workspace error: {0}")]
    Workspace(#[from] WorkspaceError),
    #[error("project persistence error: {0}")]
    Persist(#[from] ProjectPersistError),
    #[error("IO error at {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("zip archive error: {0}")]
    Zip(String),
    #[error("project actor closed unexpectedly")]
    ActorClosed,
    #[error("translation worker panicked: {0}")]
    TaskPanic(String),
}

pub struct CreateFromFilesInput {
    pub name: String,
    pub source_language: Language,
    pub target_language: Language,
    pub config: ProjectConfig,
    /// Pairs of (relative_file_name, utf8_content)
    pub files: Vec<(String, String)>,
}

type ClientCache = BTreeMap<String, (LlmConfig, Arc<LlmClient>)>;

#[derive(Clone)]
pub struct TranslateManager {
    config: Arc<RwLock<AppConfig>>,
    workspace: WorkspaceManager,
    events: EventBus,
    clients: Arc<Mutex<ClientCache>>,
    projects: Arc<RwLock<BTreeMap<String, ProjectHandle>>>,
    running: Arc<Mutex<BTreeMap<String, CancellationToken>>>,
}

impl TranslateManager {
    pub fn new(
        config: Arc<RwLock<AppConfig>>,
        workspace: WorkspaceManager,
        events: EventBus,
    ) -> Result<Self, TranslateError> {
        let manager = Self {
            config,
            workspace,
            events,
            clients: Arc::new(Mutex::new(BTreeMap::new())),
            projects: Arc::new(RwLock::new(BTreeMap::new())),
            running: Arc::new(Mutex::new(BTreeMap::new())),
        };
        manager.load_existing_projects()?;
        Ok(manager)
    }

    fn load_existing_projects(&self) -> Result<(), TranslateError> {
        let tool_dir = self.workspace.tool_dir("translate")?;
        let entries = std::fs::read_dir(&tool_dir).map_err(|source| TranslateError::Io {
            path: tool_dir.clone(),
            source,
        })?;
        let mut map = self.projects.write();
        for entry in entries.flatten() {
            let path = entry.path().join("project.trans");
            if !path.is_file() {
                continue;
            }
            match Project::load(&path) {
                Ok(proj) => {
                    let id = proj.info.id.clone();
                    let handle = ProjectHandle::spawn(proj, self.events.clone());
                    map.insert(id, handle);
                }
                Err(err) => {
                    tracing::warn!(path = %path.display(), error = %err, "skipping corrupt translate project");
                }
            }
        }
        Ok(())
    }

    fn llm_client(&self, name: &str) -> Result<Arc<LlmClient>, TranslateError> {
        let cfg = self
            .config
            .read()
            .llm_providers
            .get(name)
            .cloned()
            .ok_or_else(|| TranslateError::ProviderNotFound(name.to_string()))?;
        let mut cache = self.clients.lock();
        if let Some((cached, client)) = cache.get(name) {
            if cached == &cfg {
                return Ok(Arc::clone(client));
            }
        }
        let client = Arc::new(LlmClient::new(cfg.clone()));
        cache.insert(name.to_string(), (cfg, Arc::clone(&client)));
        Ok(client)
    }

    fn get_handle(&self, id: &str) -> Result<ProjectHandle, TranslateError> {
        self.projects
            .read()
            .get(id)
            .cloned()
            .ok_or_else(|| TranslateError::ProjectNotFound(id.to_string()))
    }

    pub fn list_projects(&self) -> Vec<ProjectSummary> {
        let mut list: Vec<ProjectSummary> = self
            .projects
            .read()
            .values()
            .map(ProjectHandle::summary_snapshot)
            .collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.updated_at_ms));
        list
    }

    pub fn get_summary(&self, id: &str) -> Result<ProjectSummary, TranslateError> {
        Ok(self.get_handle(id)?.summary_snapshot())
    }

    /// Create a translation project from uploaded text or subtitle files.
    pub fn create_from_files(
        &self,
        input: CreateFromFilesInput,
    ) -> Result<ProjectSummary, TranslateError> {
        if input.files.is_empty() {
            return Err(TranslateError::BadInput(
                "at least one file is required".into(),
            ));
        }

        let id = Uuid::now_v7().to_string();
        let dir = self.workspace.item_dir("translate", &id)?;
        let save_path = dir.join("project.trans");

        let all_subtitles = input.files.iter().all(|(name, _)| {
            Path::new(name)
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "srt" | "vtt" | "ass" | "ssa"
                    )
                })
        });

        let kind = if all_subtitles {
            ProjectKind::Subtitle
        } else {
            ProjectKind::Text
        };

        let mut file_names = BTreeSet::new();
        let mut source_items: ItemMap<String> = BTreeMap::new();
        let mut cue_meta: ItemMap<CueMeta> = BTreeMap::new();
        let mut ignore_items: ItemMap<String> = BTreeMap::new();
        let mut waiting_items: ItemMap<WaitingItem> = BTreeMap::new();

        for (raw_name, content) in input.files {
            let safe_name = WorkspaceManager::sanitize_filename(&raw_name);
            let ext = Path::new(&safe_name)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("");

            file_names.insert(safe_name.clone());

            if kind == ProjectKind::Subtitle {
                let cues = parse_subtitle_by_ext(ext, &content).unwrap_or_default();
                let mut src_map = BTreeMap::new();
                let mut meta_map = BTreeMap::new();
                let mut wait_map = BTreeMap::new();
                for cue in cues {
                    src_map.insert(cue.index, cue.text);
                    meta_map.insert(
                        cue.index,
                        CueMeta {
                            start_ms: cue.start_ms,
                            end_ms: cue.end_ms,
                            speaker: cue.speaker,
                        },
                    );
                    wait_map.insert(cue.index, WaitingItem::default());
                }
                source_items.insert(safe_name.clone(), src_map);
                cue_meta.insert(safe_name.clone(), meta_map);
                waiting_items.insert(safe_name, wait_map);
            } else {
                let normalized = content.trim_start_matches('\u{feff}').replace("\r\n", "\n");
                let mut src_map = BTreeMap::new();
                let mut ign_map = BTreeMap::new();
                let mut wait_map = BTreeMap::new();
                for (idx, line) in normalized.lines().enumerate() {
                    let line_no = idx as u64 + 1;
                    if line.trim().is_empty() {
                        ign_map.insert(line_no, line.to_string());
                    } else {
                        src_map.insert(line_no, line.to_string());
                        wait_map.insert(line_no, WaitingItem::default());
                    }
                }
                source_items.insert(safe_name.clone(), src_map);
                if !ign_map.is_empty() {
                    ignore_items.insert(safe_name.clone(), ign_map);
                }
                waiting_items.insert(safe_name, wait_map);
            }
        }

        let now = now_ms();
        let name = if input.name.trim().is_empty() {
            file_names
                .iter()
                .next()
                .cloned()
                .unwrap_or_else(|| "Untitled Project".into())
        } else {
            input.name.trim().to_string()
        };

        let project = Project {
            save_path,
            info: ProjectInfo {
                id: id.clone(),
                name,
                kind,
                files: file_names,
                source_language: input.source_language,
                target_language: input.target_language,
                running_time_ms: 0,
                token_usage: LlmUsage::default(),
                run_status: RunStatus::NotStarted,
                created_at_ms: now,
                updated_at_ms: now,
            },
            config: input.config,
            source_items,
            cue_meta,
            ignore_items,
            success_items: BTreeMap::new(),
            failure_items: BTreeMap::new(),
            waiting_items,
            translating_items: BTreeSet::new(),
        };
        project.save()?;
        let summary = project.summary();
        let handle = ProjectHandle::spawn(project, self.events.clone());
        self.projects.write().insert(id, handle);
        Ok(summary)
    }

    /// Create a subtitle translation project directly from timed cues (e.g. from xtool-subtitle).
    pub fn create_from_cues(
        &self,
        req: CreateFromCuesRequest,
    ) -> Result<ProjectSummary, TranslateError> {
        if req.cues.is_empty() {
            return Err(TranslateError::BadInput("cues cannot be empty".into()));
        }
        let id = Uuid::now_v7().to_string();
        let dir = self.workspace.item_dir("translate", &id)?;
        let save_path = dir.join("project.trans");
        let file_key = format!("{}.srt", WorkspaceManager::sanitize_filename(&req.name));

        let mut src_map = BTreeMap::new();
        let mut meta_map = BTreeMap::new();
        let mut wait_map = BTreeMap::new();

        for (idx, cue) in req.cues.into_iter().enumerate() {
            let line_no = idx as u64 + 1;
            src_map.insert(line_no, cue.text);
            meta_map.insert(
                line_no,
                CueMeta {
                    start_ms: cue.start_ms,
                    end_ms: cue.end_ms,
                    speaker: cue.speaker,
                },
            );
            wait_map.insert(line_no, WaitingItem::default());
        }

        let now = now_ms();
        let defaults = ProjectConfig::default();
        let config = ProjectConfig {
            task_limit: req.task_limit.unwrap_or(defaults.task_limit),
            retry_limit: req.retry_limit.unwrap_or(defaults.retry_limit),
            task_timeout_ms: req.task_timeout_ms.unwrap_or(defaults.task_timeout_ms),
            provider: req.provider,
        };

        let project = Project {
            save_path,
            info: ProjectInfo {
                id: id.clone(),
                name: req.name.trim().to_string(),
                kind: ProjectKind::Subtitle,
                files: BTreeSet::from([file_key.clone()]),
                source_language: req.source_language,
                target_language: req.target_language,
                running_time_ms: 0,
                token_usage: LlmUsage::default(),
                run_status: RunStatus::NotStarted,
                created_at_ms: now,
                updated_at_ms: now,
            },
            config,
            source_items: BTreeMap::from([(file_key.clone(), src_map)]),
            cue_meta: BTreeMap::from([(file_key.clone(), meta_map)]),
            ignore_items: BTreeMap::new(),
            success_items: BTreeMap::new(),
            failure_items: BTreeMap::new(),
            waiting_items: BTreeMap::from([(file_key, wait_map)]),
            translating_items: BTreeSet::new(),
        };
        project.save()?;
        let summary = project.summary();
        let handle = ProjectHandle::spawn(project, self.events.clone());
        self.projects.write().insert(id, handle);
        Ok(summary)
    }

    /// Import a local file or directory (desktop mode).
    pub fn create_from_local_path(
        &self,
        local_path: &Path,
        name: Option<String>,
        source_language: Language,
        target_language: Language,
        config: ProjectConfig,
    ) -> Result<ProjectSummary, TranslateError> {
        if !local_path.exists() {
            return Err(TranslateError::BadInput(format!(
                "path does not exist: {}",
                local_path.display()
            )));
        }
        let mut files = Vec::new();
        if local_path.is_file() {
            let fname = local_path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "input.txt".into());
            let content =
                std::fs::read_to_string(local_path).map_err(|source| TranslateError::Io {
                    path: local_path.to_path_buf(),
                    source,
                })?;
            files.push((fname, content));
        } else if local_path.is_dir() {
            for entry in WalkDir::new(local_path).into_iter().filter_map(|e| e.ok()) {
                if !entry.file_type().is_file() {
                    continue;
                }
                let ext = entry
                    .path()
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                if !matches!(ext.as_str(), "txt" | "srt" | "vtt" | "ass" | "ssa" | "md") {
                    continue;
                }
                let rel = entry
                    .path()
                    .strip_prefix(local_path)
                    .unwrap_or(entry.path())
                    .to_string_lossy()
                    .replace('\\', "_");
                if let Ok(content) = std::fs::read_to_string(entry.path()) {
                    files.push((rel, content));
                }
            }
        }
        let proj_name = name
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                local_path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "Imported Project".into());
        self.create_from_files(CreateFromFilesInput {
            name: proj_name,
            source_language,
            target_language,
            config,
            files,
        })
    }

    pub async fn start(&self, id: &str) -> Result<ProjectSummary, TranslateError> {
        let handle = self.get_handle(id)?;
        let summary = handle.summary_snapshot();
        if summary.config.provider.trim().is_empty() {
            return Err(TranslateError::BadInput(
                "project has no LLM provider configured".into(),
            ));
        }
        let client = self.llm_client(&summary.config.provider)?;

        let cancel = {
            let mut running = self.running.lock();
            if running.contains_key(id) {
                return Err(TranslateError::AlreadyRunning(id.to_string()));
            }
            let token = CancellationToken::new();
            running.insert(id.to_string(), token.clone());
            token
        };

        let running_map = Arc::clone(&self.running);
        let proj_id = id.to_string();
        let events = self.events.clone();
        let handle_clone = handle.clone();
        tokio::spawn(async move {
            let result = engine::run(client, handle_clone, cancel).await;
            running_map.lock().remove(&proj_id);
            if let Err(err) = result {
                tracing::error!(project_id = %proj_id, error = %err, "translation run failed");
                events.emit(
                    "translate",
                    "error",
                    serde_json::json!({ "project_id": proj_id, "message": err.to_string() }),
                );
            }
        });

        Ok(handle.summary_snapshot())
    }

    pub fn pause(&self, id: &str) -> Result<bool, TranslateError> {
        let _ = self.get_handle(id)?;
        if let Some(token) = self.running.lock().get(id) {
            token.cancel();
            return Ok(true);
        }
        Ok(false)
    }

    pub async fn retry_failed(&self, id: &str) -> Result<usize, TranslateError> {
        self.get_handle(id)?.retry_failed().await
    }

    pub async fn query_items(
        &self,
        id: &str,
        status: Option<String>,
        file: Option<String>,
        query: Option<String>,
        offset: usize,
        limit: usize,
    ) -> Result<ItemPage, TranslateError> {
        self.get_handle(id)?
            .items(status, file, query, offset, limit)
            .await
    }

    pub async fn update_target(
        &self,
        id: &str,
        file: &str,
        line: u64,
        target: String,
    ) -> Result<(), TranslateError> {
        self.get_handle(id)?.update_target(file, line, target).await
    }

    pub async fn update_config(
        &self,
        id: &str,
        config: ProjectConfig,
        source_language: Option<Language>,
        target_language: Option<Language>,
    ) -> Result<ProjectSummary, TranslateError> {
        self.get_handle(id)?
            .update_config(config, source_language, target_language)
            .await
    }

    pub async fn export(
        &self,
        id: &str,
        format: SubtitleFormat,
        mode: SubtitleExportMode,
    ) -> Result<ExportArtifact, TranslateError> {
        let project = self.get_handle(id)?.snapshot_project().await?;
        build_export_artifact(&project, format, mode)
    }

    pub fn delete_project(&self, id: &str) -> Result<(), TranslateError> {
        if let Some(token) = self.running.lock().remove(id) {
            token.cancel();
        }
        let removed = self.projects.write().remove(id);
        if removed.is_none() {
            return Err(TranslateError::ProjectNotFound(id.to_string()));
        }
        self.workspace.remove_item("translate", id)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xtool_core::subtitle_format::SubtitleCue;

    #[tokio::test]
    async fn subtitle_project_create_edit_and_export_all_modes_and_ass() {
        let dir = tempfile::tempdir().unwrap();
        let ws = WorkspaceManager::new(dir.path()).unwrap();
        let cfg = Arc::new(RwLock::new(AppConfig::default()));
        let mgr = TranslateManager::new(cfg, ws, EventBus::default()).unwrap();

        let summary = mgr
            .create_from_cues(CreateFromCuesRequest {
                name: "demo-video".into(),
                source_language: Language::En,
                target_language: Language::ZhHans,
                provider: "openai".into(),
                cues: vec![SubtitleCue {
                    index: 1,
                    start_ms: 500,
                    end_ms: 2_500,
                    speaker: Some("Host".into()),
                    text: "Good morning everyone".into(),
                    translation: None,
                }],
                task_limit: None,
                retry_limit: None,
                task_timeout_ms: None,
            })
            .unwrap();

        assert_eq!(summary.kind, ProjectKind::Subtitle);
        assert_eq!(summary.counts.total, 1);
        assert_eq!(summary.counts.waiting, 1);

        let file = summary.files[0].clone();
        mgr.update_target(&summary.id, &file, 1, "大家早上好".into())
            .await
            .unwrap();

        let art_ass = mgr
            .export(
                &summary.id,
                SubtitleFormat::Ass,
                SubtitleExportMode::TargetThenSource,
            )
            .await
            .unwrap();
        assert!(art_ass.filename.ends_with(".ass"));
        let ass_str = String::from_utf8(art_ass.bytes).unwrap();
        assert!(ass_str.contains(r"大家早上好\N{\rSecondary}Good morning everyone"));

        let art_srt = mgr
            .export(
                &summary.id,
                SubtitleFormat::Srt,
                SubtitleExportMode::SourceThenTarget,
            )
            .await
            .unwrap();
        let srt_str = String::from_utf8(art_srt.bytes).unwrap();
        assert!(srt_str.contains("Good morning everyone\n大家早上好\n"));
    }
}
