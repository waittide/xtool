#![allow(clippy::all)]

pub mod align;
pub mod audio;
pub mod engine;
pub mod engines;
pub mod formatting;
pub mod keyword_boost;
pub mod manifest;
pub mod model_manager;
pub mod post_process;
pub mod types;
pub mod utils;
pub mod vad;
pub mod vendor;

pub use engine::{ContentFormatting, Engine, EngineConfig, TranscribeOutput};
pub use formatting::{CensorStyle, PostProcessConfig, TextCase, TextDensity, process_segments};
pub use model_manager::ModelManager;
pub use types::{
    Callbacks, DiarizeBackend, LabeledProgressFn, NewSegmentFn, ProgressType, Segment,
    SegmentStage, SpeakersIdentifiedFn, TranscribeOptions, WordTimestamp,
};
pub use utils::{get_translate_languages, get_whisper_languages};
pub use vad::get_segments;

/// Convenience function to list all cached local ASR models.
pub fn list_cached_models(cache_dir: &std::path::Path) -> eyre::Result<Vec<String>> {
    let engine = Engine::new(EngineConfig {
        cache_dir: cache_dir.to_path_buf(),
        ..Default::default()
    });
    engine.list_cached_models()
}

/// Convenience function to delete a cached local ASR model.
pub fn delete_cached_model(cache_dir: &std::path::Path, model_name: &str) -> bool {
    let engine = Engine::new(EngineConfig {
        cache_dir: cache_dir.to_path_buf(),
        ..Default::default()
    });
    engine.delete_cached_model(model_name)
}
