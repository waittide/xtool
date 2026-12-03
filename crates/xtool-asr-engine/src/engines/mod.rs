//! Pure-Rust ONNX transcription engine backends:
//! - **Parakeet**: NVIDIA NeMo Parakeet TDT (ONNX)
//! - **SenseVoice**: FunAudioLLM SenseVoice zh/en/ja/ko/yue (ONNX)
//! - **Canary**: NVIDIA Canary multilingual (ONNX)
//! - **Moonshine**: Useful Sensors Moonshine (ONNX)
//! - **Cohere**: Cohere Transcribe int4 (ONNX)
//! - **GigaAM**: Sber GigaAM v3 CTC (ONNX)
//! - **OmniAsr**: Meta Omni-ASR 300M CTC (ONNX)

use crate::engine::EngineConfig;
use crate::manifest::Engine as ModelEngine;
use crate::types::{LabeledProgressFn, NewSegmentFn, Segment, SpeechSegment, TranscribeOptions};
use eyre::{Result, eyre};
use std::path::Path;

pub mod canary;
pub mod cohere;
pub mod gigaam;
pub mod moonshine;
pub mod omni_asr;
pub mod onnx;
pub mod parakeet;
pub mod sense_voice;

pub use canary::transcribe_canary;
pub use cohere::transcribe_cohere;
pub use gigaam::transcribe_gigaam;
pub use moonshine::transcribe_moonshine;
pub use omni_asr::transcribe_omni_asr;
pub use parakeet::transcribe_parakeet;
pub use sense_voice::transcribe_sense_voice;

#[allow(clippy::too_many_arguments)]
pub async fn run_engine(
    engine_kind: ModelEngine,
    model_path: &Path,
    speech_segments: Vec<SpeechSegment>,
    options: &TranscribeOptions,
    native_target: Option<&str>,
    cfg: &EngineConfig,
    progress: Option<&LabeledProgressFn>,
    new_segment_callback: Option<&NewSegmentFn>,
    abort_callback: Option<Box<dyn Fn() -> bool + Send + Sync>>,
) -> Result<(Vec<Segment>, Option<String>)> {
    let use_gpu = cfg.use_gpu;
    match engine_kind {
        ModelEngine::Parakeet => {
            crate::engines::parakeet::transcribe_parakeet(
                model_path,
                speech_segments,
                options,
                use_gpu,
                progress,
                new_segment_callback,
                abort_callback,
            )
            .await
        }
        ModelEngine::Moonshine => {
            let (variant, _lang) =
                crate::engines::moonshine::moonshine_variant_from_model_name(&options.model)
                    .ok_or_else(|| eyre!("Unknown Moonshine model: {}", options.model))?;

            crate::engines::moonshine::transcribe_moonshine(
                model_path,
                variant,
                speech_segments,
                options,
                use_gpu,
                progress,
                new_segment_callback,
                abort_callback,
            )
            .await
        }
        ModelEngine::Whisper => {
            eyre::bail!(
                "GGML whisper.cpp models require C++/cmake and are disabled in pure-Rust XTool. Use an ONNX model (sense-voice, parakeet, orukeet, canary, moonshine, omni-asr) or Cloud ASR."
            )
        }
        ModelEngine::SenseVoice => {
            crate::engines::sense_voice::transcribe_sense_voice(
                model_path,
                speech_segments,
                options,
                use_gpu,
                progress,
                new_segment_callback,
                abort_callback,
            )
            .await
        }
        ModelEngine::Canary => {
            crate::engines::canary::transcribe_canary(
                model_path,
                speech_segments,
                options,
                native_target,
                use_gpu,
                progress,
                new_segment_callback,
                abort_callback,
            )
            .await
        }
        ModelEngine::Cohere => {
            crate::engines::cohere::transcribe_cohere(
                model_path,
                speech_segments,
                options,
                use_gpu,
                progress,
                new_segment_callback,
                abort_callback,
            )
            .await
        }
        ModelEngine::Gigaam => {
            crate::engines::gigaam::transcribe_gigaam(
                model_path,
                speech_segments,
                options,
                use_gpu,
                progress,
                new_segment_callback,
                abort_callback,
            )
            .await
        }
        ModelEngine::OmniAsr => {
            crate::engines::omni_asr::transcribe_omni_asr(
                model_path,
                speech_segments,
                options,
                use_gpu,
                progress,
                new_segment_callback,
                abort_callback,
            )
            .await
        }
    }
}
