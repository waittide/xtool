//! Domain models for translation projects (`.trans` JSON format).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use xtool_core::language::Language;
use xtool_core::llm::LlmUsage;
use xtool_core::persist::atomic_write;
use xtool_core::subtitle_format::SubtitleCue;

/// Outer key: relative logical file name inside project; Inner key: 1-based line or cue index.
pub type ItemMap<T> = BTreeMap<String, BTreeMap<u64, T>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectKind {
    #[default]
    Text,
    Subtitle,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProjectConfig {
    pub task_limit: u64,
    pub retry_limit: u64,
    pub task_timeout_ms: u64,
    pub provider: String,
}

impl Default for ProjectConfig {
    fn default() -> Self {
        Self {
            task_limit: 4,
            retry_limit: 3,
            task_timeout_ms: 120_000,
            provider: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct SuccessItem {
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct FailureItem {
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct WaitingItem {
    pub retry_times: u64,
    pub next_retry_at_ms: u64,
}

/// Optional timing & speaker metadata attached to subtitle translation items.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct CueMeta {
    pub start_ms: u64,
    pub end_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    Success,
    Failure,
    Translating,
    Waiting,
}

impl ItemStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
            Self::Translating => "translating",
            Self::Waiting => "waiting",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemCounts {
    pub total: u64,
    pub ignore: u64,
    pub success: u64,
    pub failure: u64,
    pub translating: u64,
    pub waiting: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    #[default]
    NotStarted,
    Running,
    Paused,
    Completed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProjectInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: ProjectKind,
    pub files: BTreeSet<String>,
    pub source_language: Language,
    pub target_language: Language,
    #[serde(default)]
    pub running_time_ms: u64,
    #[serde(default)]
    pub token_usage: LlmUsage,
    #[serde(default)]
    pub run_status: RunStatus,
    #[serde(default)]
    pub created_at_ms: u64,
    #[serde(default)]
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Project {
    #[serde(skip)]
    pub save_path: PathBuf,
    pub info: ProjectInfo,
    pub config: ProjectConfig,
    pub source_items: ItemMap<String>,
    #[serde(default)]
    pub cue_meta: ItemMap<CueMeta>,
    #[serde(default)]
    pub ignore_items: ItemMap<String>,
    #[serde(default)]
    pub success_items: ItemMap<SuccessItem>,
    #[serde(default)]
    pub failure_items: ItemMap<FailureItem>,
    #[serde(default)]
    pub waiting_items: ItemMap<WaitingItem>,
    #[serde(skip)]
    pub translating_items: BTreeSet<(String, u64)>,
}

#[derive(Debug, Error)]
pub enum ProjectPersistError {
    #[error("project IO error at {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("project JSON error at {path}: {source}")]
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },
}

impl Project {
    pub fn load(path: &Path) -> Result<Self, ProjectPersistError> {
        let raw = std::fs::read_to_string(path).map_err(|source| ProjectPersistError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let mut proj: Self =
            serde_json::from_str(&raw).map_err(|source| ProjectPersistError::Json {
                path: path.to_path_buf(),
                source,
            })?;
        proj.save_path = path.to_path_buf();
        if proj.info.run_status == RunStatus::Running {
            // Process exited while running -> recover to Paused cleanly.
            proj.info.run_status = RunStatus::Paused;
        }
        Ok(proj)
    }

    pub fn save(&self) -> Result<(), ProjectPersistError> {
        let json =
            serde_json::to_string_pretty(self).map_err(|source| ProjectPersistError::Json {
                path: self.save_path.clone(),
                source,
            })?;
        atomic_write(&self.save_path, &json).map_err(|source| ProjectPersistError::Io {
            path: self.save_path.clone(),
            source,
        })
    }

    pub fn counts(&self) -> ItemCounts {
        fn count_map<T>(m: &ItemMap<T>) -> u64 {
            m.values().map(|inner| inner.len() as u64).sum()
        }
        ItemCounts {
            total: count_map(&self.source_items),
            ignore: count_map(&self.ignore_items),
            success: count_map(&self.success_items),
            failure: count_map(&self.failure_items),
            translating: self.translating_items.len() as u64,
            waiting: count_map(&self.waiting_items),
        }
    }

    pub fn summary(&self) -> ProjectSummary {
        ProjectSummary {
            id: self.info.id.clone(),
            name: self.info.name.clone(),
            kind: self.info.kind,
            files: self.info.files.iter().cloned().collect(),
            source_language: self.info.source_language,
            target_language: self.info.target_language,
            running_time_ms: self.info.running_time_ms,
            token_usage: self.info.token_usage,
            run_status: self.info.run_status,
            created_at_ms: self.info.created_at_ms,
            updated_at_ms: self.info.updated_at_ms,
            config: self.config.clone(),
            counts: self.counts(),
        }
    }

    pub fn item_status(&self, file: &str, line: u64) -> ItemStatus {
        if self.translating_items.contains(&(file.to_string(), line)) {
            return ItemStatus::Translating;
        }
        if self
            .success_items
            .get(file)
            .is_some_and(|m| m.contains_key(&line))
        {
            return ItemStatus::Success;
        }
        if self
            .failure_items
            .get(file)
            .is_some_and(|m| m.contains_key(&line))
        {
            return ItemStatus::Failure;
        }
        ItemStatus::Waiting
    }

    pub fn mark_success(&mut self, file: &str, line: u64, target: String, usage: LlmUsage) {
        self.translating_items.remove(&(file.to_string(), line));
        if let Some(m) = self.waiting_items.get_mut(file) {
            m.remove(&line);
        }
        if let Some(m) = self.failure_items.get_mut(file) {
            m.remove(&line);
        }
        self.success_items
            .entry(file.to_string())
            .or_default()
            .insert(line, SuccessItem { target });
        self.info.token_usage.input += usage.input;
        self.info.token_usage.output += usage.output;
    }

    pub fn mark_failure_or_requeue(
        &mut self,
        file: &str,
        line: u64,
        retry_count: u64,
        reason: String,
        now_ms: u64,
    ) -> bool {
        self.translating_items.remove(&(file.to_string(), line));
        let next_retry = retry_count + 1;
        if next_retry <= self.config.retry_limit {
            // Exponential backoff: 2s, 4s, 8s, capped at 30s
            let backoff_ms = (2_000u64 << retry_count.min(4)).min(30_000);
            self.waiting_items
                .entry(file.to_string())
                .or_default()
                .insert(
                    line,
                    WaitingItem {
                        retry_times: next_retry,
                        next_retry_at_ms: now_ms + backoff_ms,
                    },
                );
            true
        } else {
            self.failure_items
                .entry(file.to_string())
                .or_default()
                .insert(line, FailureItem { reason });
            false
        }
    }

    pub fn retry_all_failed(&mut self) -> usize {
        let mut count = 0usize;
        let failed = std::mem::take(&mut self.failure_items);
        for (file, lines) in failed {
            let waiting_entry = self.waiting_items.entry(file).or_default();
            for (line, _) in lines {
                waiting_entry.insert(line, WaitingItem::default());
                count += 1;
            }
        }
        if count > 0 && self.info.run_status == RunStatus::Completed {
            self.info.run_status = RunStatus::Paused;
        }
        count
    }

    pub fn restore_translating_to_waiting(&mut self) {
        let active = std::mem::take(&mut self.translating_items);
        for (file, line) in active {
            self.waiting_items
                .entry(file)
                .or_default()
                .insert(line, WaitingItem::default());
        }
    }

    /// Reconstruct timed subtitle cues for a given logical file inside a Subtitle project.
    pub fn to_subtitle_cues(&self, file: &str) -> Vec<SubtitleCue> {
        let Some(sources) = self.source_items.get(file) else {
            return Vec::new();
        };
        let metas = self.cue_meta.get(file);
        let successes = self.success_items.get(file);
        let mut cues = Vec::with_capacity(sources.len());
        for (&idx, text) in sources {
            let meta = metas.and_then(|m| m.get(&idx));
            let translation = successes
                .and_then(|m| m.get(&idx))
                .map(|s| s.target.clone());
            cues.push(SubtitleCue {
                index: idx,
                start_ms: meta.map(|m| m.start_ms).unwrap_or(0),
                end_ms: meta.map(|m| m.end_ms).unwrap_or(0),
                speaker: meta.and_then(|m| m.speaker.clone()),
                text: text.clone(),
                translation,
            });
        }
        cues
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub kind: ProjectKind,
    pub files: Vec<String>,
    pub source_language: Language,
    pub target_language: Language,
    pub running_time_ms: u64,
    pub token_usage: LlmUsage,
    pub run_status: RunStatus,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub config: ProjectConfig,
    pub counts: ItemCounts,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemView {
    pub file: String,
    pub line: u64,
    pub status: ItemStatus,
    pub source: String,
    pub target: Option<String>,
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemPage {
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    pub items: Vec<ItemView>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateFromCuesRequest {
    pub name: String,
    pub source_language: Language,
    pub target_language: Language,
    pub provider: String,
    pub cues: Vec<SubtitleCue>,
    #[serde(default)]
    pub task_limit: Option<u64>,
    #[serde(default)]
    pub retry_limit: Option<u64>,
    #[serde(default)]
    pub task_timeout_ms: Option<u64>,
}
