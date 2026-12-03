//! Domain models for subtitle / transcription projects.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use xtool_core::persist::atomic_write;
use xtool_core::subtitle_format::SubtitleCue;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AsrBackendKind {
    #[default]
    Cloud,
    Local,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TranscribeJobStatus {
    #[default]
    Idle,
    Preparing,
    Transcribing,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct WordTiming {
    pub word: String,
    pub start_ms: u64,
    pub end_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probability: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct TranscriptSegment {
    pub id: u64,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<WordTiming>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct SpeakerInfo {
    pub id: String,
    pub name: String,
    pub color: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct MediaMetadata {
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default)]
    pub has_video: bool,
    #[serde(default)]
    pub has_audio: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct TranscribeParams {
    pub backend: AsrBackendKind,
    /// Cloud ASR provider name in config.toml (used when backend == Cloud)
    pub asr_provider: String,
    /// Local model id from models.json (used when backend == Local)
    pub local_model: String,
    /// ISO language code or "auto"
    pub language: String,
    pub enable_diarize: bool,
    pub max_speakers: Option<usize>,
    pub enable_vad: bool,
    pub use_gpu: bool,
    pub prompt: Option<String>,
}

impl Default for TranscribeParams {
    fn default() -> Self {
        Self {
            backend: AsrBackendKind::Cloud,
            asr_provider: String::new(),
            local_model: "whisper-small".to_string(),
            language: "auto".to_string(),
            enable_diarize: false,
            max_speakers: None,
            enable_vad: true,
            use_gpu: true,
            prompt: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SubtitleProject {
    #[serde(skip)]
    pub save_path: PathBuf,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<MediaMetadata>,
    /// Relative filename of the media inside the project workspace directory
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_file: Option<String>,
    pub status: TranscribeJobStatus,
    #[serde(default)]
    pub progress: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_language: Option<String>,
    #[serde(default)]
    pub last_params: TranscribeParams,
    #[serde(default)]
    pub speakers: Vec<SpeakerInfo>,
    #[serde(default)]
    pub segments: Vec<TranscriptSegment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_translate_project_id: Option<String>,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleProjectSummary {
    pub id: String,
    pub name: String,
    pub media: Option<MediaMetadata>,
    pub status: TranscribeJobStatus,
    pub progress: u8,
    pub stage_label: Option<String>,
    pub error_message: Option<String>,
    pub detected_language: Option<String>,
    pub segment_count: usize,
    pub translated_count: usize,
    pub speaker_count: usize,
    pub linked_translate_project_id: Option<String>,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

#[derive(Debug, Error)]
pub enum SubtitlePersistError {
    #[error("subtitle IO error at {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("subtitle JSON error at {path}: {source}")]
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },
}

const SPEAKER_PALETTE: &[&str] = &[
    "#3b82f6", "#10b981", "#f59e0b", "#ef4444", "#8b5cf6", "#ec4899", "#06b6d4", "#84cc16",
];

pub fn default_speaker_color(idx: usize) -> String {
    SPEAKER_PALETTE[idx % SPEAKER_PALETTE.len()].to_string()
}

impl SubtitleProject {
    pub fn load(path: &Path) -> Result<Self, SubtitlePersistError> {
        let raw = std::fs::read_to_string(path).map_err(|source| SubtitlePersistError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let mut proj: Self =
            serde_json::from_str(&raw).map_err(|source| SubtitlePersistError::Json {
                path: path.to_path_buf(),
                source,
            })?;
        proj.save_path = path.to_path_buf();
        if matches!(
            proj.status,
            TranscribeJobStatus::Preparing | TranscribeJobStatus::Transcribing
        ) {
            proj.status = TranscribeJobStatus::Cancelled;
            proj.stage_label = Some("Interrupted by server restart".into());
        }
        Ok(proj)
    }

    pub fn save(&self) -> Result<(), SubtitlePersistError> {
        let json =
            serde_json::to_string_pretty(self).map_err(|source| SubtitlePersistError::Json {
                path: self.save_path.clone(),
                source,
            })?;
        atomic_write(&self.save_path, &json).map_err(|source| SubtitlePersistError::Io {
            path: self.save_path.clone(),
            source,
        })
    }

    pub fn summary(&self) -> SubtitleProjectSummary {
        let translated_count = self
            .segments
            .iter()
            .filter(|s| {
                s.translation
                    .as_deref()
                    .is_some_and(|t| !t.trim().is_empty())
            })
            .count();
        SubtitleProjectSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            media: self.media.clone(),
            status: self.status,
            progress: self.progress,
            stage_label: self.stage_label.clone(),
            error_message: self.error_message.clone(),
            detected_language: self.detected_language.clone(),
            segment_count: self.segments.len(),
            translated_count,
            speaker_count: self.speakers.len(),
            linked_translate_project_id: self.linked_translate_project_id.clone(),
            created_at_ms: self.created_at_ms,
            updated_at_ms: self.updated_at_ms,
        }
    }

    pub fn speaker_display_name(&self, speaker_id: Option<&str>) -> Option<String> {
        let id = speaker_id?;
        self.speakers
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.name.clone())
            .or_else(|| Some(format!("Speaker {id}")))
    }

    pub fn to_subtitle_cues(&self) -> Vec<SubtitleCue> {
        self.segments
            .iter()
            .enumerate()
            .map(|(idx, seg)| SubtitleCue {
                index: idx as u64 + 1,
                start_ms: seg.start_ms,
                end_ms: seg.end_ms,
                speaker: self.speaker_display_name(seg.speaker_id.as_deref()),
                text: seg.text.clone(),
                translation: seg.translation.clone(),
            })
            .collect()
    }

    /// Rebuild missing speaker entries from segment `speaker_id`s.
    pub fn ensure_speakers_from_segments(&mut self) {
        let mut existing: std::collections::HashSet<String> =
            self.speakers.iter().map(|s| s.id.clone()).collect();
        for seg in &self.segments {
            if let Some(ref sp_id) = seg.speaker_id {
                if !sp_id.trim().is_empty() && !existing.contains(sp_id) {
                    let idx = self.speakers.len();
                    self.speakers.push(SpeakerInfo {
                        id: sp_id.clone(),
                        name: format!("Speaker {sp_id}"),
                        color: default_speaker_color(idx),
                    });
                    existing.insert(sp_id.clone());
                }
            }
        }
    }
}
