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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleTrackKind {
    #[default]
    Text,
    Bitmap,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct EmbeddedSubtitleTrack {
    pub stream_index: usize,
    pub subtitle_index: usize,
    pub codec_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub is_forced: bool,
    pub kind: SubtitleTrackKind,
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
    #[serde(default)]
    pub subtitle_tracks: Vec<EmbeddedSubtitleTrack>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleWriteTarget {
    #[default]
    Source,
    Translation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OcrMode {
    BitmapTrack,
    #[default]
    Hardsub,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OcrBackendKind {
    #[default]
    Local,
    Remote,
}

/// Normalized crop region (`0.0..=1.0`) for video hardsub OCR.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct OcrRoi {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Default for OcrRoi {
    fn default() -> Self {
        Self {
            x: 0.05,
            y: 0.72,
            width: 0.90,
            height: 0.25,
        }
    }
}

impl OcrRoi {
    pub fn clamped(self) -> Self {
        let x = self.x.clamp(0.0, 0.95);
        let y = self.y.clamp(0.0, 0.95);
        let width = self.width.clamp(0.05, 1.0 - x);
        let height = self.height.clamp(0.05, 1.0 - y);
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct OcrParams {
    pub mode: OcrMode,
    pub backend: OcrBackendKind,
    /// Embedded bitmap subtitle stream index (used when `mode == BitmapTrack`)
    pub stream_index: Option<usize>,
    /// Local PP-OCR recognition model id (e.g. "ocr-chinese", "ocr-english", "ocr-latin", ...)
    pub local_model: String,
    /// Remote Vision LLM provider name in config.toml (used when `backend == Remote`)
    pub llm_provider: String,
    /// Optional language hint for remote Vision LLM
    pub language: String,
    /// Write recognized text into source or translation column
    pub target: SubtitleWriteTarget,
    /// Sampling rate for hardsub / non-PGS bitmap rendering (`0.5..=5.0`)
    pub fps: f32,
    /// Normalized crop box for hardsub OCR
    pub roi: OcrRoi,
    /// Concurrency for remote Vision LLM requests
    pub concurrency: usize,
}

impl Default for OcrParams {
    fn default() -> Self {
        Self {
            mode: OcrMode::Hardsub,
            backend: OcrBackendKind::Local,
            stream_index: None,
            local_model: "ocr-chinese".to_string(),
            llm_provider: String::new(),
            language: "auto".to_string(),
            target: SubtitleWriteTarget::Source,
            fps: 2.0,
            roi: OcrRoi::default(),
            concurrency: 4,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ExtractTrackRequest {
    pub stream_index: usize,
    #[serde(default)]
    pub target: SubtitleWriteTarget,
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
            local_model: "sense-voice".to_string(),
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

    /// Apply extracted or OCR'd cues to either `Source` (replacing segments) or
    /// `Translation` (aligning by timestamp overlap onto existing segments).
    pub fn apply_subtitle_cues(&mut self, cues: Vec<SubtitleCue>, target: SubtitleWriteTarget) {
        match target {
            SubtitleWriteTarget::Source => {
                self.segments = cues
                    .into_iter()
                    .enumerate()
                    .map(|(idx, c)| TranscriptSegment {
                        id: idx as u64 + 1,
                        start_ms: c.start_ms,
                        end_ms: c.end_ms,
                        text: c.text,
                        translation: c.translation,
                        speaker_id: c.speaker,
                        words: Vec::new(),
                    })
                    .collect();
                self.ensure_speakers_from_segments();
            }
            SubtitleWriteTarget::Translation => {
                if self.segments.is_empty() {
                    self.segments = cues
                        .into_iter()
                        .enumerate()
                        .map(|(idx, c)| TranscriptSegment {
                            id: idx as u64 + 1,
                            start_ms: c.start_ms,
                            end_ms: c.end_ms,
                            text: String::new(),
                            translation: Some(c.text),
                            speaker_id: c.speaker,
                            words: Vec::new(),
                        })
                        .collect();
                    return;
                }

                for seg in &mut self.segments {
                    let mut matched: Vec<&str> = Vec::new();
                    for cue in &cues {
                        let overlap_start = seg.start_ms.max(cue.start_ms);
                        let overlap_end = seg.end_ms.min(cue.end_ms);
                        if overlap_end > overlap_start {
                            let overlap = overlap_end - overlap_start;
                            let cue_dur = cue.end_ms.saturating_sub(cue.start_ms).max(1);
                            let seg_dur = seg.end_ms.saturating_sub(seg.start_ms).max(1);
                            if overlap * 3 >= cue_dur.min(seg_dur) {
                                let t = cue.text.trim();
                                if !t.is_empty() {
                                    matched.push(t);
                                }
                            }
                        }
                    }
                    if !matched.is_empty() {
                        seg.translation = Some(matched.join("\n"));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_subtitle_cues_aligns_translation_by_timestamp_overlap() {
        let mut proj = SubtitleProject {
            save_path: PathBuf::new(),
            id: "p1".into(),
            name: "demo".into(),
            media: None,
            media_file: None,
            status: TranscribeJobStatus::Idle,
            progress: 0,
            stage_label: None,
            error_message: None,
            detected_language: None,
            last_params: TranscribeParams::default(),
            speakers: Vec::new(),
            segments: Vec::new(),
            linked_translate_project_id: None,
            created_at_ms: 0,
            updated_at_ms: 0,
        };

        proj.apply_subtitle_cues(
            vec![
                SubtitleCue {
                    index: 1,
                    start_ms: 1000,
                    end_ms: 3000,
                    text: "Hello world".into(),
                    translation: None,
                    speaker: None,
                },
                SubtitleCue {
                    index: 2,
                    start_ms: 4000,
                    end_ms: 6000,
                    text: "Good morning".into(),
                    translation: None,
                    speaker: None,
                },
            ],
            SubtitleWriteTarget::Source,
        );
        assert_eq!(proj.segments.len(), 2);

        proj.apply_subtitle_cues(
            vec![
                SubtitleCue {
                    index: 1,
                    start_ms: 1100,
                    end_ms: 2900,
                    text: "你好世界".into(),
                    translation: None,
                    speaker: None,
                },
                SubtitleCue {
                    index: 2,
                    start_ms: 4200,
                    end_ms: 5900,
                    text: "早上好".into(),
                    translation: None,
                    speaker: None,
                },
            ],
            SubtitleWriteTarget::Translation,
        );
        assert_eq!(proj.segments[0].translation.as_deref(), Some("你好世界"));
        assert_eq!(proj.segments[1].translation.as_deref(), Some("早上好"));
    }
}
