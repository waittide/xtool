//! Cloud / Remote ASR backend supporting OpenAI `/v1/audio/transcriptions`-compatible APIs.

use std::path::Path;
use std::time::Duration;

use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use tokio_util::sync::CancellationToken;
use xtool_core::config::AsrProviderConfig;
use xtool_core::http::EventBus;

use crate::media::prepare_cloud_audio_chunks;
use crate::model::{TranscribeParams, TranscriptSegment, WordTiming};

const CHUNK_SECONDS: u64 = 600; // 10 minutes per chunk at 64kbps (~4.8MB)

#[derive(Debug, Deserialize)]
struct VerboseTranscriptionResponse {
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    text: String,
    #[serde(default)]
    segments: Vec<VerboseSegment>,
    #[serde(default)]
    words: Vec<VerboseWord>,
}

#[derive(Debug, Deserialize)]
struct VerboseSegment {
    start: f64,
    end: f64,
    text: String,
}

#[derive(Debug, Deserialize)]
struct VerboseWord {
    word: String,
    start: f64,
    end: f64,
}

pub struct AsrTranscriptionResult {
    pub detected_language: Option<String>,
    pub segments: Vec<TranscriptSegment>,
}

#[allow(clippy::too_many_arguments)]
pub async fn transcribe_cloud(
    project_id: &str,
    provider: &AsrProviderConfig,
    ffmpeg_bin: &str,
    media_path: &Path,
    work_dir: &Path,
    params: &TranscribeParams,
    events: &EventBus,
    cancel: &CancellationToken,
) -> Result<AsrTranscriptionResult, String> {
    events.emit(
        "subtitle",
        "progress",
        serde_json::json!({
            "project_id": project_id,
            "status": "preparing",
            "progress": 5,
            "stage_label": "Extracting audio chunks for Cloud ASR",
        }),
    );

    let chunk_dir = work_dir.join("cloud_chunks");
    let _ = tokio::fs::remove_dir_all(&chunk_dir).await;
    let chunks =
        prepare_cloud_audio_chunks(ffmpeg_bin, media_path, &chunk_dir, CHUNK_SECONDS).await?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())?;
    let url = format!(
        "{}/audio/transcriptions",
        provider.base_url.trim().trim_end_matches('/')
    );

    let mut all_segments: Vec<TranscriptSegment> = Vec::new();
    let mut detected_language: Option<String> = None;
    let total_chunks = chunks.len().max(1);

    for (idx, chunk) in chunks.into_iter().enumerate() {
        if cancel.is_cancelled() {
            let _ = tokio::fs::remove_dir_all(&chunk_dir).await;
            return Err("cancelled".into());
        }

        let pct = 10 + ((idx * 85) / total_chunks) as u8;
        events.emit(
            "subtitle",
            "progress",
            serde_json::json!({
                "project_id": project_id,
                "status": "transcribing",
                "progress": pct,
                "stage_label": format!("Transcribing chunk {}/{}", idx + 1, total_chunks),
            }),
        );

        let bytes = tokio::fs::read(&chunk.path)
            .await
            .map_err(|e| format!("failed reading chunk: {e}"))?;
        let part = Part::bytes(bytes)
            .file_name(format!("chunk_{idx}.mp3"))
            .mime_str("audio/mpeg")
            .map_err(|e| e.to_string())?;

        let mut form = Form::new()
            .part("file", part)
            .text("model", provider.model.clone())
            .text("response_format", "verbose_json")
            .text("timestamp_granularities[]", "segment")
            .text("timestamp_granularities[]", "word");

        if !params.language.trim().is_empty() && params.language != "auto" {
            form = form.text("language", params.language.clone());
        }
        let prompt = params
            .prompt
            .as_deref()
            .or(provider.prompt.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(p) = prompt {
            form = form.text("prompt", p.to_string());
        }

        let req_fut = client
            .post(&url)
            .bearer_auth(&provider.api_key)
            .multipart(form)
            .send();

        let resp = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = tokio::fs::remove_dir_all(&chunk_dir).await;
                return Err("cancelled".into());
            }
            res = req_fut => res.map_err(|e| format!("Cloud ASR HTTP error: {e}"))?,
        };

        let status = resp.status();
        let body = resp.text().await.map_err(|e| e.to_string())?;
        if !status.is_success() {
            let _ = tokio::fs::remove_dir_all(&chunk_dir).await;
            return Err(format!("Cloud ASR returned HTTP {status}: {body}"));
        }

        let parsed: VerboseTranscriptionResponse = serde_json::from_str(&body)
            .map_err(|e| format!("failed parsing Cloud ASR JSON response: {e}: {body}"))?;

        if detected_language.is_none() {
            detected_language = parsed.language;
        }

        if parsed.segments.is_empty() && !parsed.text.trim().is_empty() {
            let seg = TranscriptSegment {
                id: (all_segments.len() as u64) + 1,
                start_ms: chunk.offset_ms,
                end_ms: chunk.offset_ms + CHUNK_SECONDS * 1000,
                text: parsed.text.trim().to_string(),
                translation: None,
                speaker_id: None,
                words: Vec::new(),
            };
            events.emit(
                "subtitle",
                "segment",
                serde_json::json!({ "project_id": project_id, "segment": &seg }),
            );
            all_segments.push(seg);
        } else {
            let chunk_words: Vec<WordTiming> = parsed
                .words
                .into_iter()
                .map(|w| WordTiming {
                    word: w.word,
                    start_ms: chunk.offset_ms + (w.start.max(0.0) * 1000.0).round() as u64,
                    end_ms: chunk.offset_ms + (w.end.max(0.0) * 1000.0).round() as u64,
                    probability: None,
                })
                .collect();

            for seg_in in parsed.segments {
                let text = seg_in.text.trim().to_string();
                if text.is_empty() {
                    continue;
                }
                let start_ms = chunk.offset_ms + (seg_in.start.max(0.0) * 1000.0).round() as u64;
                let end_ms = chunk
                    .offset_ms
                    .saturating_add((seg_in.end.max(0.0) * 1000.0).round() as u64)
                    .max(start_ms + 100);
                let words: Vec<WordTiming> = chunk_words
                    .iter()
                    .filter(|w| {
                        w.start_ms >= start_ms.saturating_sub(50) && w.end_ms <= end_ms + 50
                    })
                    .cloned()
                    .collect();

                let seg = TranscriptSegment {
                    id: (all_segments.len() as u64) + 1,
                    start_ms,
                    end_ms,
                    text,
                    translation: None,
                    speaker_id: None,
                    words,
                };
                events.emit(
                    "subtitle",
                    "segment",
                    serde_json::json!({ "project_id": project_id, "segment": &seg }),
                );
                all_segments.push(seg);
            }
        }
    }

    let _ = tokio::fs::remove_dir_all(&chunk_dir).await;

    Ok(AsrTranscriptionResult {
        detected_language,
        segments: all_segments,
    })
}
