//! Subtitle OCR pipeline supporting:
//! - Embedded Blu-ray PGS (`.sup`) and DVD/DVB bitmap subtitle tracks
//! - Video hardsub frame sampling inside a configurable ROI
//! - Local pure-Rust PaddleOCR ONNX (`xtool-ocr-engine`) & Remote Vision LLM (`xtool-core::llm`)

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use xtool_core::http::EventBus;
use xtool_core::llm::{LlmClient, LlmConfig};
use xtool_core::subtitle_format::SubtitleCue;

use crate::media::{extract_hardsub_frames, extract_pgs_sup_track, render_bitmap_track_frames};
use crate::model::{
    MediaMetadata, OcrBackendKind, OcrMode, OcrParams, SubtitleTrackKind, TranscriptSegment,
};

struct CandidateFrame {
    start_ms: u64,
    end_ms: u64,
    bytes: Vec<u8>,
    mime_type: &'static str,
}

#[derive(Clone)]
struct RawRecognition {
    start_ms: u64,
    end_ms: u64,
    text: String,
    confidence: f32,
}

#[allow(clippy::too_many_arguments)]
pub async fn run_subtitle_ocr(
    project_id: &str,
    ffmpeg_bin: &str,
    models_dir: &Path,
    media_path: &Path,
    media_meta: Option<&MediaMetadata>,
    work_dir: &Path,
    params: &OcrParams,
    llm_config: Option<LlmConfig>,
    events: &EventBus,
    cancel: &CancellationToken,
) -> Result<Vec<SubtitleCue>, String> {
    let ocr_work = work_dir.join("ocr_work");
    let _ = tokio::fs::remove_dir_all(&ocr_work).await;
    tokio::fs::create_dir_all(&ocr_work)
        .await
        .map_err(|e| format!("failed creating ocr work dir: {e}"))?;

    let result = run_subtitle_ocr_inner(
        project_id, ffmpeg_bin, models_dir, media_path, media_meta, &ocr_work, params, llm_config,
        events, cancel,
    )
    .await;

    let _ = tokio::fs::remove_dir_all(&ocr_work).await;
    result
}

#[allow(clippy::too_many_arguments)]
async fn run_subtitle_ocr_inner(
    project_id: &str,
    ffmpeg_bin: &str,
    models_dir: &Path,
    media_path: &Path,
    media_meta: Option<&MediaMetadata>,
    ocr_work: &Path,
    params: &OcrParams,
    llm_config: Option<LlmConfig>,
    events: &EventBus,
    cancel: &CancellationToken,
) -> Result<Vec<SubtitleCue>, String> {
    let emit_progress = |pct: u8, label: &str| {
        events.emit(
            "subtitle",
            "progress",
            serde_json::json!({
                "project_id": project_id,
                "status": "transcribing",
                "progress": pct,
                "stage_label": label,
            }),
        );
    };

    emit_progress(5, "提取字幕画面...");

    let (candidates, is_exact_pgs, step_ms) = match params.mode {
        OcrMode::BitmapTrack => {
            let track = media_meta
                .and_then(|m| {
                    if let Some(idx) = params.stream_index {
                        m.subtitle_tracks.iter().find(|t| t.stream_index == idx)
                    } else {
                        m.subtitle_tracks
                            .iter()
                            .find(|t| t.kind == SubtitleTrackKind::Bitmap)
                    }
                })
                .ok_or_else(|| "未找到可识别的内封图形字幕轨".to_string())?;

            if track.kind != SubtitleTrackKind::Bitmap {
                return Err(format!(
                    "轨道 #{} ({}) 是文本字幕，可直接一键提取，无需 OCR",
                    track.stream_index, track.codec_name
                ));
            }

            let codec_lower = track.codec_name.to_ascii_lowercase();
            let is_pgs = codec_lower == "hdmv_pgs_subtitle" || codec_lower == "pgssub";
            if is_pgs {
                let sup_path = ocr_work.join("track.sup");
                extract_pgs_sup_track(ffmpeg_bin, media_path, track.stream_index, &sup_path)
                    .await?;
                if cancel.is_cancelled() {
                    return Err("OCR 已取消".into());
                }
                emit_progress(18, "解析 PGS 位图字幕...");
                let frames = decode_pgs_frames(&sup_path).await?;
                (frames, true, 120u64)
            } else {
                let fps = params.fps.clamp(0.5, 4.0);
                let step_ms = (1000.0 / fps as f64).round() as u64;
                let rendered = render_bitmap_track_frames(
                    ffmpeg_bin,
                    media_path,
                    track.stream_index,
                    fps,
                    media_meta.and_then(|m| m.duration_ms),
                    ocr_work,
                )
                .await?;
                if cancel.is_cancelled() {
                    return Err("OCR 已取消".into());
                }
                emit_progress(20, "过滤空白字幕帧...");
                let frames =
                    deduplicate_extracted_frames(rendered, step_ms, "image/png", true, 1.5).await?;
                (frames, false, step_ms)
            }
        }
        OcrMode::Hardsub => {
            let fps = params.fps.clamp(0.5, 5.0);
            let step_ms = (1000.0 / fps as f64).round() as u64;
            let raw_frames =
                extract_hardsub_frames(ffmpeg_bin, media_path, params.roi, fps, ocr_work).await?;
            if cancel.is_cancelled() {
                return Err("OCR 已取消".into());
            }
            emit_progress(20, "画面去重中...");
            let frames =
                deduplicate_extracted_frames(raw_frames, step_ms, "image/jpeg", false, 5.5).await?;
            (frames, false, step_ms)
        }
    };

    if candidates.is_empty() {
        return Ok(Vec::new());
    }

    let total = candidates.len();
    emit_progress(25, &format!("准备识别 {total} 帧画面..."));

    let recognitions = match params.backend {
        OcrBackendKind::Local => {
            run_local_ocr(
                project_id,
                models_dir,
                &params.local_model,
                candidates,
                events,
                cancel,
            )
            .await?
        }
        OcrBackendKind::Remote => {
            let cfg = llm_config.ok_or_else(|| "未选择远程视觉模型 Provider".to_string())?;
            run_remote_vlm_ocr(
                project_id,
                cfg,
                &params.language,
                params.concurrency.clamp(1, 8),
                candidates,
                events,
                cancel,
            )
            .await?
        }
    };

    emit_progress(96, "合并去重时间轴...");
    let cues = if is_exact_pgs {
        merge_recognitions(recognitions, 0.92, 150, 100)
    } else {
        merge_recognitions(recognitions, 0.82, (step_ms * 2).max(400), 200)
    };

    Ok(cues)
}

#[cfg(feature = "local-ocr")]
async fn decode_pgs_frames(sup_path: &Path) -> Result<Vec<CandidateFrame>, String> {
    let path = sup_path.to_path_buf();
    let decoded =
        tokio::task::spawn_blocking(move || xtool_ocr_engine::pgs::decode_pgs_file(&path))
            .await
            .map_err(|e| format!("PGS decode task error: {e}"))?
            .map_err(|e| format!("PGS 解析失败: {e}"))?;

    Ok(decoded
        .into_iter()
        .map(|f| CandidateFrame {
            start_ms: f.start_ms,
            end_ms: f.end_ms,
            bytes: f.png_bytes,
            mime_type: "image/png",
        })
        .collect())
}

#[cfg(not(feature = "local-ocr"))]
async fn decode_pgs_frames(_sup_path: &Path) -> Result<Vec<CandidateFrame>, String> {
    Err("当前构建未启用 local-ocr 特性，无法解析 PGS 字幕".into())
}

async fn deduplicate_extracted_frames(
    frames: Vec<(u64, PathBuf)>,
    step_ms: u64,
    mime_type: &'static str,
    skip_blank: bool,
    mad_thresh: f32,
) -> Result<Vec<CandidateFrame>, String> {
    tokio::task::spawn_blocking(move || {
        let mut out: Vec<CandidateFrame> = Vec::new();
        let mut prev_fp: Option<Vec<u8>> = None;

        for (ts_ms, path) in frames {
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let Ok(img) = image::load_from_memory(&bytes) else {
                continue;
            };
            let gray = img
                .resize_exact(64, 16, image::imageops::FilterType::Triangle)
                .to_luma8()
                .into_raw();

            if skip_blank {
                let mut edge_sum = 0u64;
                for y in 0..16usize {
                    for x in 1..64usize {
                        edge_sum += gray[y * 64 + x].abs_diff(gray[y * 64 + x - 1]) as u64;
                    }
                }
                let edge_energy = edge_sum as f32 / (63.0 * 16.0);
                if edge_energy < 0.35 {
                    prev_fp = None;
                    continue;
                }
            }

            if let Some(ref last_fp) = prev_fp {
                let diff: u64 = last_fp
                    .iter()
                    .zip(gray.iter())
                    .map(|(&a, &b)| a.abs_diff(b) as u64)
                    .sum();
                let mad = diff as f32 / gray.len().max(1) as f32;
                if mad < mad_thresh {
                    if let Some(last_frame) = out.last_mut() {
                        last_frame.end_ms = ts_ms + step_ms;
                    }
                    continue;
                }
            }

            prev_fp = Some(gray);
            out.push(CandidateFrame {
                start_ms: ts_ms,
                end_ms: ts_ms + step_ms,
                bytes,
                mime_type,
            });
        }
        Ok(out)
    })
    .await
    .map_err(|e| format!("frame dedup task failed: {e}"))?
}

#[cfg(feature = "local-ocr")]
async fn run_local_ocr(
    project_id: &str,
    models_dir: &Path,
    local_model: &str,
    candidates: Vec<CandidateFrame>,
    events: &EventBus,
    cancel: &CancellationToken,
) -> Result<Vec<RawRecognition>, String> {
    events.emit(
        "subtitle",
        "progress",
        serde_json::json!({
            "project_id": project_id,
            "status": "preparing",
            "progress": 26,
            "stage_label": format!("准备本地 OCR 模型 ({local_model})..."),
        }),
    );

    let (det_path, rec_path, dict_path) =
        crate::manifest::ensure_ocr_bundle_paths(models_dir, local_model, events, cancel).await?;

    if cancel.is_cancelled() {
        return Err("OCR 已取消".into());
    }

    let proj_id = project_id.to_string();
    let ev = events.clone();
    let cancel_flag = cancel.clone();

    tokio::task::spawn_blocking(move || {
        let mut engine = xtool_ocr_engine::OcrEngine::new(&det_path, &rec_path, &dict_path)
            .map_err(|e| format!("初始化本地 OCR 引擎失败: {e}"))?;

        let total = candidates.len().max(1);
        let mut results = Vec::with_capacity(candidates.len());
        let mut emitted = 0u64;

        for (idx, frame) in candidates.into_iter().enumerate() {
            if cancel_flag.is_cancelled() {
                return Err("OCR 已取消".into());
            }

            let pct = 30 + ((idx + 1) * 65 / total) as u8;
            ev.emit(
                "subtitle",
                "progress",
                serde_json::json!({
                    "project_id": proj_id,
                    "status": "transcribing",
                    "progress": pct.min(95),
                    "stage_label": format!("本地 OCR 识别 {}/{total}", idx + 1),
                }),
            );

            match engine.recognize_bytes(&frame.bytes) {
                Ok(res) => {
                    let trimmed = res.text.trim().to_string();
                    if !trimmed.is_empty() {
                        emitted += 1;
                        let seg = TranscriptSegment {
                            id: emitted,
                            start_ms: frame.start_ms,
                            end_ms: frame.end_ms,
                            text: trimmed.clone(),
                            translation: None,
                            speaker_id: None,
                            words: Vec::new(),
                        };
                        ev.emit(
                            "subtitle",
                            "segment",
                            serde_json::json!({ "project_id": proj_id, "segment": seg }),
                        );
                        results.push(RawRecognition {
                            start_ms: frame.start_ms,
                            end_ms: frame.end_ms,
                            text: trimmed,
                            confidence: res.confidence,
                        });
                    }
                }
                Err(err) => {
                    tracing::warn!(frame = idx, error = %err, "local OCR failed on frame");
                }
            }
        }

        Ok(results)
    })
    .await
    .map_err(|e| format!("local OCR worker panicked: {e}"))?
}

#[cfg(not(feature = "local-ocr"))]
async fn run_local_ocr(
    _project_id: &str,
    _models_dir: &Path,
    _local_model: &str,
    _candidates: Vec<CandidateFrame>,
    _events: &EventBus,
    _cancel: &CancellationToken,
) -> Result<Vec<RawRecognition>, String> {
    Err("当前构建未启用本地 OCR 引擎，请切换为远程视觉模型或启用 local-ocr 特性重新编译".into())
}

async fn run_remote_vlm_ocr(
    project_id: &str,
    llm_config: LlmConfig,
    language: &str,
    concurrency: usize,
    candidates: Vec<CandidateFrame>,
    events: &EventBus,
    cancel: &CancellationToken,
) -> Result<Vec<RawRecognition>, String> {
    let total = candidates.len();
    let client = Arc::new(LlmClient::new(llm_config));
    let sem = Arc::new(Semaphore::new(concurrency.clamp(1, 8)));
    let done = Arc::new(AtomicUsize::new(0));
    let lang_hint = if language.trim().is_empty() || language == "auto" {
        None
    } else {
        Some(language.to_string())
    };

    let mut handles = Vec::with_capacity(total);
    for (idx, frame) in candidates.into_iter().enumerate() {
        let client = Arc::clone(&client);
        let sem = Arc::clone(&sem);
        let done = Arc::clone(&done);
        let cancel = cancel.clone();
        let events = events.clone();
        let proj_id = project_id.to_string();
        let lang_hint = lang_hint.clone();

        handles.push(tokio::spawn(async move {
            let _permit = tokio::select! {
                _ = cancel.cancelled() => return Err("OCR 已取消".to_string()),
                p = sem.acquire_owned() => p.map_err(|e| e.to_string())?,
            };
            if cancel.is_cancelled() {
                return Err("OCR 已取消".to_string());
            }

            let text = tokio::select! {
                _ = cancel.cancelled() => return Err("OCR 已取消".to_string()),
                res = client.ocr_image(
                    &frame.bytes,
                    frame.mime_type,
                    lang_hint.as_deref(),
                    Some(Duration::from_secs(60)),
                ) => res.map_err(|e| format!("远程视觉 OCR 失败 (帧 #{}): {e}", idx + 1))?,
            };

            let finished = done.fetch_add(1, Ordering::Relaxed) + 1;
            let pct = 30 + (finished * 65 / total.max(1)) as u8;
            events.emit(
                "subtitle",
                "progress",
                serde_json::json!({
                    "project_id": proj_id,
                    "status": "transcribing",
                    "progress": pct.min(95),
                    "stage_label": format!("远程视觉 OCR {finished}/{total}"),
                }),
            );

            let trimmed = text.trim().to_string();
            if !trimmed.is_empty() {
                let seg = TranscriptSegment {
                    id: idx as u64 + 1,
                    start_ms: frame.start_ms,
                    end_ms: frame.end_ms,
                    text: trimmed.clone(),
                    translation: None,
                    speaker_id: None,
                    words: Vec::new(),
                };
                events.emit(
                    "subtitle",
                    "segment",
                    serde_json::json!({ "project_id": proj_id, "segment": seg }),
                );
            }

            Ok(RawRecognition {
                start_ms: frame.start_ms,
                end_ms: frame.end_ms,
                text: trimmed,
                confidence: 0.95,
            })
        }));
    }

    let mut ordered = Vec::with_capacity(total);
    for h in handles {
        let item = h.await.map_err(|e| format!("OCR task join error: {e}"))??;
        ordered.push(item);
    }
    Ok(ordered)
}

fn merge_recognitions(
    items: Vec<RawRecognition>,
    similarity_threshold: f32,
    max_gap_ms: u64,
    min_duration_ms: u64,
) -> Vec<SubtitleCue> {
    #[cfg(feature = "local-ocr")]
    {
        let spans = items
            .into_iter()
            .map(|r| xtool_ocr_engine::dedup::RawOcrSpan {
                start_ms: r.start_ms,
                end_ms: r.end_ms,
                text: r.text,
                confidence: r.confidence,
            })
            .collect();
        xtool_ocr_engine::dedup::merge_ocr_spans(
            spans,
            similarity_threshold,
            max_gap_ms,
            min_duration_ms,
        )
        .into_iter()
        .enumerate()
        .map(|(idx, c)| SubtitleCue {
            index: idx as u64 + 1,
            start_ms: c.start_ms,
            end_ms: c.end_ms,
            text: c.text,
            translation: None,
            speaker: None,
        })
        .collect()
    }

    #[cfg(not(feature = "local-ocr"))]
    {
        let _ = similarity_threshold;
        let mut out: Vec<SubtitleCue> = Vec::new();
        for r in items {
            let trimmed = r.text.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(last) = out.last_mut() {
                if r.start_ms.saturating_sub(last.end_ms) <= max_gap_ms && last.text == trimmed {
                    last.end_ms = last.end_ms.max(r.end_ms);
                    continue;
                }
            }
            if r.end_ms.saturating_sub(r.start_ms) >= min_duration_ms {
                out.push(SubtitleCue {
                    index: out.len() as u64 + 1,
                    start_ms: r.start_ms,
                    end_ms: r.end_ms,
                    text: trimmed.to_string(),
                    translation: None,
                    speaker: None,
                });
            }
        }
        out
    }
}
