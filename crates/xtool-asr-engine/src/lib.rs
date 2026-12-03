pub mod align;
pub mod audio;
pub mod engine;
pub mod engines;
pub mod formatting;
pub mod ggml_header;
pub mod keyword_boost;
pub mod manifest;
pub mod model_manager;
pub mod post_process;
pub mod types;
pub mod utils;
pub mod vad;
pub mod vendor;

// Re-exports (crate users only need these)
pub use engine::{ContentFormatting, Engine, EngineConfig, TranscribeOutput};
pub use formatting::{CensorStyle, PostProcessConfig, TextCase, TextDensity, process_segments};
pub use model_manager::ModelManager;
pub use types::{
    Callbacks, DiarizeBackend, LabeledProgressFn, NewSegmentFn, ProgressType, Segment,
    SegmentStage, SpeakersIdentifiedFn, TranscribeOptions, WordTimestamp,
};
pub use utils::{get_translate_languages, get_whisper_languages};
pub use vad::get_segments;

/// Install whisper.cpp logging hooks so output is routed through Rust's tracing system
/// instead of raw stderr, allowing filters to suppress chatty internal logs.
pub use whisper_rs::install_logging_hooks;

/// Convenience function to list all cached Whisper models.
/// Creates a temporary Engine with default config (except cache_dir) to access the cache.
pub fn list_cached_models(cache_dir: &std::path::Path) -> eyre::Result<Vec<String>> {
    let engine = Engine::new(EngineConfig {
        cache_dir: cache_dir.to_path_buf(),
        ..Default::default()
    });
    engine.list_cached_models()
}

/// Convenience function to delete a cached Whisper model.
/// Creates a temporary Engine with default config (except cache_dir) to access the cache.
/// Returns true if successfully deleted, false if model doesn't exist or deletion failed.
pub fn delete_cached_model(cache_dir: &std::path::Path, model_name: &str) -> bool {
    let engine = Engine::new(EngineConfig {
        cache_dir: cache_dir.to_path_buf(),
        ..Default::default()
    });
    engine.delete_cached_model(model_name)
}
