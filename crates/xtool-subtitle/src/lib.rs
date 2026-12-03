//! Subtitle & ASR workbench crate:
//! - Audio/video media workspace, FFmpeg preprocessing, HTTP Range playback streaming
//! - Cloud ASR (OpenAI-compatible `/audio/transcriptions` with automatic chunking)
//! - Local offline ASR + Speaker Diarization (feature-gated `xtool-asr-engine` / `xtool-diarize`)
//! - Unified `models.json` catalog and HuggingFace model cache manager
//! - Subtitle editor, speaker management, multi-mode SRT/VTT/ASS/TXT export, and Translate handoff

pub mod http;
pub mod local_asr;
pub mod manager;
pub mod manifest;
pub mod media;
pub mod model;
pub mod ocr;
pub mod remote_asr;

pub use manager::{SubtitleError, SubtitleManager};
pub use model::{
    AsrBackendKind, EmbeddedSubtitleTrack, ExtractTrackRequest, MediaMetadata, OcrBackendKind,
    OcrMode, OcrParams, OcrRoi, SpeakerInfo, SubtitleProject, SubtitleProjectSummary,
    SubtitleTrackKind, SubtitleWriteTarget, TranscribeJobStatus, TranscribeParams,
    TranscriptSegment, WordTiming,
};

pub const HAS_LOCAL_ASR: bool = cfg!(feature = "local-asr");
pub const HAS_LOCAL_OCR: bool = cfg!(feature = "local-ocr");
