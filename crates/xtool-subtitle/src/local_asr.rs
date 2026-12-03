//! Pure-Rust local offline ASR & speaker diarization backend powered by `xtool-asr-engine`
//! (ONNX Runtime multi-engines + Silero VAD ONNX + pure-Rust Diarization, zero cmake).

use std::path::Path;

use tokio_util::sync::CancellationToken;
use xtool_core::http::EventBus;

use crate::model::TranscribeParams;
use crate::remote_asr::AsrTranscriptionResult;

#[cfg(feature = "local-asr")]
#[allow(clippy::too_many_arguments)]
pub async fn transcribe_local(
    project_id: &str,
    ffmpeg_bin: &str,
    models_dir: &Path,
    media_path: &Path,
    work_dir: &Path,
    params: &TranscribeParams,
    events: &EventBus,
    cancel: &CancellationToken,
) -> Result<AsrTranscriptionResult, String> {
    use std::sync::Arc;

    use crate::media::extract_wav_16k;
    use crate::model::{TranscriptSegment, WordTiming};

    events.emit(
        "subtitle",
        "progress",
        serde_json::json!({
            "project_id": project_id,
            "status": "preparing",
            "progress": 5,
            "stage_label": "Extracting 16kHz PCM audio",
        }),
    );

    let wav_path = work_dir.join("audio_16k.wav");
    extract_wav_16k(ffmpeg_bin, media_path, &wav_path).await?;
    let wav_str = wav_path.to_string_lossy().into_owned();

    let mut engine = xtool_asr_engine::Engine::new(xtool_asr_engine::EngineConfig {
        cache_dir: models_dir.to_path_buf(),
        use_gpu: Some(params.use_gpu),
        ..Default::default()
    });

    let keywords = params
        .prompt
        .as_deref()
        .map(|p| {
            p.split([',', '\n', '，'])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .filter(|v| !v.is_empty());

    let options = xtool_asr_engine::TranscribeOptions {
        model: params.local_model.clone(),
        lang: if params.language == "auto" || params.language.trim().is_empty() {
            Some("auto".to_string())
        } else {
            Some(params.language.clone())
        },
        enable_diarize: Some(params.enable_diarize),
        max_speakers: params.max_speakers,
        enable_vad: Some(params.enable_vad),
        advanced: keywords.map(|kw| xtool_asr_engine::types::AdvancedTranscribe {
            keywords: Some(kw),
            ..Default::default()
        }),
        ..Default::default()
    };

    let proj_id_prog = project_id.to_string();
    let events_prog = events.clone();
    let proj_id_seg = project_id.to_string();
    let events_seg = events.clone();
    let cancel_flag = cancel.clone();

    let callbacks = xtool_asr_engine::Callbacks {
        progress: Some(Arc::new(move |pct, _kind, label| {
            events_prog.emit(
                "subtitle",
                "progress",
                serde_json::json!({
                    "project_id": proj_id_prog,
                    "status": "transcribing",
                    "progress": pct.clamp(0, 100),
                    "stage_label": label,
                }),
            );
        })),
        new_segment_callback: Some(Arc::new(move |idx, seg, _stage| {
            let item = TranscriptSegment {
                id: idx as u64 + 1,
                start_ms: (seg.start.max(0.0) * 1000.0).round() as u64,
                end_ms: (seg.end.max(0.0) * 1000.0).round() as u64,
                text: seg.text.clone(),
                translation: None,
                speaker_id: seg.speaker_id.clone(),
                words: seg
                    .words
                    .as_ref()
                    .map(|ws| {
                        ws.iter()
                            .map(|w| WordTiming {
                                word: w.text.clone(),
                                start_ms: (w.start.max(0.0) * 1000.0).round() as u64,
                                end_ms: (w.end.max(0.0) * 1000.0).round() as u64,
                                probability: w.probability,
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            };
            events_seg.emit(
                "subtitle",
                "segment",
                serde_json::json!({ "project_id": proj_id_seg, "segment": item }),
            );
        })),
        is_cancelled: Some(Arc::new(move || cancel_flag.is_cancelled())),
        speakers_identified: None,
    };

    let output = engine
        .transcribe_audio(
            &wav_str,
            options,
            None,
            None,
            None,
            None,
            None,
            Some(callbacks),
        )
        .await
        .map_err(|e| format!("Local ASR failed: {e}"))?;

    let _ = tokio::fs::remove_file(&wav_path).await;

    let segments = output
        .segments
        .into_iter()
        .enumerate()
        .map(|(idx, seg)| TranscriptSegment {
            id: idx as u64 + 1,
            start_ms: (seg.start.max(0.0) * 1000.0).round() as u64,
            end_ms: (seg.end.max(0.0) * 1000.0).round() as u64,
            text: seg.text,
            translation: None,
            speaker_id: seg.speaker_id,
            words: seg
                .words
                .unwrap_or_default()
                .into_iter()
                .map(|w| WordTiming {
                    word: w.text,
                    start_ms: (w.start.max(0.0) * 1000.0).round() as u64,
                    end_ms: (w.end.max(0.0) * 1000.0).round() as u64,
                    probability: w.probability,
                })
                .collect(),
        })
        .collect();

    Ok(AsrTranscriptionResult {
        detected_language: (!output.language.trim().is_empty()).then_some(output.language),
        segments,
    })
}

#[cfg(not(feature = "local-asr"))]
#[allow(clippy::too_many_arguments)]
pub async fn transcribe_local(
    _project_id: &str,
    _ffmpeg_bin: &str,
    _models_dir: &Path,
    _media_path: &Path,
    _work_dir: &Path,
    _params: &TranscribeParams,
    _events: &EventBus,
    _cancel: &CancellationToken,
) -> Result<AsrTranscriptionResult, String> {
    Err(
        "Local offline ASR engine is disabled in this build. Rebuild with `--features local-asr` or switch backend to Cloud ASR."
            .to_string(),
    )
}
