//! FFmpeg media probing, audio extraction/chunking, and HTTP Range streaming for media playback.

use std::collections::HashMap;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::header::{ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, RANGE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::process::Command;
use tokio_util::io::ReaderStream;

use crate::model::{EmbeddedSubtitleTrack, MediaMetadata, OcrRoi, SubtitleTrackKind};

fn resolve_ffprobe_bin(ffmpeg_bin: &str) -> PathBuf {
    let p = Path::new(ffmpeg_bin);
    if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
        let name = if cfg!(windows) {
            "ffprobe.exe"
        } else {
            "ffprobe"
        };
        let candidate = parent.join(name);
        if candidate.exists() {
            return candidate;
        }
    }
    PathBuf::from(if cfg!(windows) {
        "ffprobe.exe"
    } else {
        "ffprobe"
    })
}

#[derive(Deserialize)]
struct ProbeOutput {
    #[serde(default)]
    streams: Vec<ProbeStream>,
    #[serde(default)]
    format: Option<ProbeFormat>,
}

#[derive(Deserialize)]
struct ProbeStream {
    #[serde(default)]
    index: usize,
    #[serde(default)]
    codec_type: Option<String>,
    #[serde(default)]
    codec_name: Option<String>,
    #[serde(default)]
    tags: HashMap<String, String>,
    #[serde(default)]
    disposition: ProbeDisposition,
}

#[derive(Deserialize, Default)]
struct ProbeDisposition {
    #[serde(default)]
    default: i32,
    #[serde(default)]
    forced: i32,
}

fn classify_subtitle_codec(codec_name: &str) -> SubtitleTrackKind {
    match codec_name.to_ascii_lowercase().as_str() {
        "hdmv_pgs_subtitle" | "pgssub" | "dvd_subtitle" | "dvdsub" | "dvb_subtitle" | "dvbsub"
        | "xsub" => SubtitleTrackKind::Bitmap,
        _ => SubtitleTrackKind::Text,
    }
}

#[derive(Deserialize)]
struct ProbeFormat {
    #[serde(default)]
    duration: Option<String>,
}

/// Probe media duration and stream types using `ffprobe` (gracefully degrades if unavailable).
pub async fn probe_media(ffmpeg_bin: &str, path: &Path, filename: &str) -> MediaMetadata {
    let size_bytes = tokio::fs::metadata(path)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    let mime_type = mime_guess::from_path(filename)
        .first_or_octet_stream()
        .to_string();

    let mut meta = MediaMetadata {
        filename: filename.to_string(),
        mime_type: mime_type.clone(),
        size_bytes,
        duration_ms: None,
        has_video: mime_type.starts_with("video/"),
        has_audio: mime_type.starts_with("audio/") || mime_type.starts_with("video/"),
        subtitle_tracks: Vec::new(),
    };

    let ffprobe = resolve_ffprobe_bin(ffmpeg_bin);
    let Ok(output) = Command::new(ffprobe)
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .output()
        .await
    else {
        return meta;
    };

    if !output.status.success() {
        return meta;
    }

    if let Ok(parsed) = serde_json::from_slice::<ProbeOutput>(&output.stdout) {
        if !parsed.streams.is_empty() {
            meta.has_video = parsed
                .streams
                .iter()
                .any(|s| s.codec_type.as_deref() == Some("video"));
            meta.has_audio = parsed
                .streams
                .iter()
                .any(|s| s.codec_type.as_deref() == Some("audio"));

            let mut sub_idx = 0usize;
            for s in &parsed.streams {
                if s.codec_type.as_deref() != Some("subtitle") {
                    continue;
                }
                let codec = s.codec_name.clone().unwrap_or_else(|| "unknown".into());
                let language = s
                    .tags
                    .get("language")
                    .or_else(|| s.tags.get("LANGUAGE"))
                    .cloned()
                    .filter(|v| !v.trim().is_empty());
                let title = s
                    .tags
                    .get("title")
                    .or_else(|| s.tags.get("TITLE"))
                    .cloned()
                    .filter(|v| !v.trim().is_empty());
                meta.subtitle_tracks.push(EmbeddedSubtitleTrack {
                    stream_index: s.index,
                    subtitle_index: sub_idx,
                    kind: classify_subtitle_codec(&codec),
                    codec_name: codec,
                    language,
                    title,
                    is_default: s.disposition.default != 0,
                    is_forced: s.disposition.forced != 0,
                });
                sub_idx += 1;
            }
        }
        if let Some(dur_s) = parsed
            .format
            .and_then(|f| f.duration)
            .and_then(|d| d.parse::<f64>().ok())
        {
            if dur_s.is_finite() && dur_s > 0.0 {
                meta.duration_ms = Some((dur_s * 1000.0).round() as u64);
            }
        }
    }
    meta
}

/// Extract 16 kHz mono 16-bit PCM WAV using ffmpeg for local ASR engines.
pub async fn extract_wav_16k(
    ffmpeg_bin: &str,
    input: &Path,
    output_wav: &Path,
) -> Result<(), String> {
    let status = Command::new(ffmpeg_bin)
        .args(["-y", "-i"])
        .arg(input)
        .args(["-vn", "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"])
        .arg(output_wav)
        .output()
        .await
        .map_err(|e| format!("failed to spawn ffmpeg ({ffmpeg_bin}): {e}"))?;

    if !status.status.success() {
        let stderr = String::from_utf8_lossy(&status.stderr);
        return Err(format!("ffmpeg audio extraction failed: {stderr}"));
    }
    Ok(())
}

/// Extract an embedded text subtitle stream as UTF-8 SRT via ffmpeg.
pub async fn extract_text_subtitle_track(
    ffmpeg_bin: &str,
    input: &Path,
    stream_index: usize,
) -> Result<String, String> {
    let output = Command::new(ffmpeg_bin)
        .args(["-v", "error", "-i"])
        .arg(input)
        .args([
            "-map",
            &format!("0:{stream_index}"),
            "-c:s",
            "srt",
            "-f",
            "srt",
            "pipe:1",
        ])
        .output()
        .await
        .map_err(|e| format!("failed to spawn ffmpeg ({ffmpeg_bin}): {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ffmpeg subtitle track extraction failed: {stderr}"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Demux a Blu-ray PGS (`hdmv_pgs_subtitle`) track directly into raw `.sup` bytes.
pub async fn extract_pgs_sup_track(
    ffmpeg_bin: &str,
    input: &Path,
    stream_index: usize,
    output_sup: &Path,
) -> Result<(), String> {
    let output = Command::new(ffmpeg_bin)
        .args(["-y", "-v", "error", "-i"])
        .arg(input)
        .args([
            "-map",
            &format!("0:{stream_index}"),
            "-c:s",
            "copy",
            "-f",
            "sup",
        ])
        .arg(output_sup)
        .output()
        .await
        .map_err(|e| format!("failed to spawn ffmpeg ({ffmpeg_bin}): {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ffmpeg PGS extraction failed: {stderr}"));
    }
    Ok(())
}

/// Extract cropped video frames at `fps` for hardsub OCR, returning `(timestamp_ms, jpeg_path)`.
pub async fn extract_hardsub_frames(
    ffmpeg_bin: &str,
    input: &Path,
    roi: OcrRoi,
    fps: f32,
    out_dir: &Path,
) -> Result<Vec<(u64, PathBuf)>, String> {
    tokio::fs::create_dir_all(out_dir)
        .await
        .map_err(|e| e.to_string())?;
    let roi = roi.clamped();
    let fps = fps.clamp(0.5, 5.0);
    let vf = format!(
        "fps={fps:.3},crop=max(16\\,iw*{:.4}):max(16\\,ih*{:.4}):iw*{:.4}:ih*{:.4}",
        roi.width, roi.height, roi.x, roi.y
    );
    let pattern = out_dir.join("frame_%06d.jpg");

    let output = Command::new(ffmpeg_bin)
        .args(["-y", "-v", "error", "-i"])
        .arg(input)
        .args(["-an", "-sn", "-vf", &vf, "-q:v", "3"])
        .arg(&pattern)
        .output()
        .await
        .map_err(|e| format!("failed to spawn ffmpeg ({ffmpeg_bin}): {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ffmpeg hardsub frame extraction failed: {stderr}"));
    }

    collect_numbered_frames(out_dir, "jpg", fps).await
}

/// Render non-PGS bitmap subtitles (DVD VobSub / DVB) onto a clean black canvas at `fps`.
pub async fn render_bitmap_track_frames(
    ffmpeg_bin: &str,
    input: &Path,
    stream_index: usize,
    fps: f32,
    duration_ms: Option<u64>,
    out_dir: &Path,
) -> Result<Vec<(u64, PathBuf)>, String> {
    tokio::fs::create_dir_all(out_dir)
        .await
        .map_err(|e| e.to_string())?;
    let fps = fps.clamp(0.5, 4.0);
    let dur_secs = duration_ms
        .map(|d| (d as f64 / 1000.0).ceil().max(1.0))
        .unwrap_or(14_400.0);
    let filter = format!(
        "color=c=black:s=1280x720:r={fps:.3}:d={dur_secs:.1}[bg];[bg][0:{stream_index}]overlay=shortest=1:eof_action=pass[out]"
    );
    let pattern = out_dir.join("frame_%06d.png");

    let output = Command::new(ffmpeg_bin)
        .args(["-y", "-v", "error", "-i"])
        .arg(input)
        .args([
            "-filter_complex",
            &filter,
            "-map",
            "[out]",
            "-an",
            "-vsync",
            "cfr",
        ])
        .arg(&pattern)
        .output()
        .await
        .map_err(|e| format!("failed to spawn ffmpeg ({ffmpeg_bin}): {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ffmpeg bitmap subtitle rendering failed: {stderr}"));
    }

    collect_numbered_frames(out_dir, "png", fps).await
}

async fn collect_numbered_frames(
    out_dir: &Path,
    ext: &str,
    fps: f32,
) -> Result<Vec<(u64, PathBuf)>, String> {
    let mut files = Vec::new();
    let mut rd = tokio::fs::read_dir(out_dir)
        .await
        .map_err(|e| e.to_string())?;
    while let Some(entry) = rd.next_entry().await.map_err(|e| e.to_string())? {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) == Some(ext) {
            files.push(p);
        }
    }
    files.sort();
    let step_ms = (1000.0 / fps as f64).round() as u64;
    Ok(files
        .into_iter()
        .enumerate()
        .map(|(i, p)| (i as u64 * step_ms, p))
        .collect())
}

pub struct AudioChunk {
    pub path: PathBuf,
    pub offset_ms: u64,
}

/// Prepare compressed mono MP3 chunks (<= 10 min each, 64 kbps ~= 4.8 MB/chunk)
/// so arbitrarily long audio/video files fit under OpenAI's 25 MB upload limit.
pub async fn prepare_cloud_audio_chunks(
    ffmpeg_bin: &str,
    input: &Path,
    work_dir: &Path,
    chunk_seconds: u64,
) -> Result<Vec<AudioChunk>, String> {
    tokio::fs::create_dir_all(work_dir)
        .await
        .map_err(|e| e.to_string())?;

    let pattern = work_dir.join("chunk_%04d.mp3");
    let output = Command::new(ffmpeg_bin)
        .args(["-y", "-i"])
        .arg(input)
        .args([
            "-vn",
            "-ar",
            "16000",
            "-ac",
            "1",
            "-b:a",
            "64k",
            "-f",
            "segment",
            "-segment_time",
            &chunk_seconds.to_string(),
            "-reset_timestamps",
            "1",
        ])
        .arg(&pattern)
        .output()
        .await
        .map_err(|e| format!("failed to spawn ffmpeg ({ffmpeg_bin}): {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ffmpeg chunking failed: {stderr}"));
    }

    let mut files: Vec<PathBuf> = Vec::new();
    let mut rd = tokio::fs::read_dir(work_dir)
        .await
        .map_err(|e| e.to_string())?;
    while let Some(entry) = rd.next_entry().await.map_err(|e| e.to_string())? {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) == Some("mp3") {
            files.push(p);
        }
    }
    files.sort();
    if files.is_empty() {
        return Err("ffmpeg produced no audio chunks".into());
    }

    let mut chunks = Vec::with_capacity(files.len());
    let mut cursor_ms = 0u64;
    for path in files {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let meta = probe_media(ffmpeg_bin, &path, &name).await;
        let dur = meta.duration_ms.unwrap_or(chunk_seconds * 1000);
        chunks.push(AudioChunk {
            path,
            offset_ms: cursor_ms,
        });
        cursor_ms += dur;
    }
    Ok(chunks)
}

/// Serve a local media file with full HTTP `206 Partial Content` Range support.
pub async fn serve_media_range(path: &Path, req_headers: &HeaderMap) -> Response {
    let Ok(mut file) = tokio::fs::File::open(path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(meta) = file.metadata().await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let total = meta.len();
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let content_type = HeaderValue::from_str(mime.as_ref())
        .unwrap_or(HeaderValue::from_static("application/octet-stream"));

    if total == 0 {
        let mut res = (StatusCode::OK, Body::empty()).into_response();
        res.headers_mut().insert(CONTENT_TYPE, content_type);
        res.headers_mut()
            .insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        return res;
    }

    if let Some(range_val) = req_headers.get(RANGE).and_then(|v| v.to_str().ok()) {
        if let Some((start, end)) = parse_byte_range(range_val, total) {
            let len = end - start + 1;
            if file.seek(SeekFrom::Start(start)).await.is_err() {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
            let stream = ReaderStream::new(file.take(len));
            let mut res = (StatusCode::PARTIAL_CONTENT, Body::from_stream(stream)).into_response();
            let h = res.headers_mut();
            h.insert(CONTENT_TYPE, content_type);
            h.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
            if let Ok(v) = HeaderValue::from_str(&len.to_string()) {
                h.insert(CONTENT_LENGTH, v);
            }
            if let Ok(v) = HeaderValue::from_str(&format!("bytes {start}-{end}/{total}")) {
                h.insert(CONTENT_RANGE, v);
            }
            return res;
        }
        let mut res = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
        if let Ok(v) = HeaderValue::from_str(&format!("bytes */{total}")) {
            res.headers_mut().insert(CONTENT_RANGE, v);
        }
        return res;
    }

    let stream = ReaderStream::new(file);
    let mut res = (StatusCode::OK, Body::from_stream(stream)).into_response();
    let h = res.headers_mut();
    h.insert(CONTENT_TYPE, content_type);
    h.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(v) = HeaderValue::from_str(&total.to_string()) {
        h.insert(CONTENT_LENGTH, v);
    }
    res
}

fn parse_byte_range(header: &str, total: u64) -> Option<(u64, u64)> {
    let spec = header.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (s, e) = first.split_once('-')?;
    if s.is_empty() {
        let suffix: u64 = e.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        return Some((start, total - 1));
    }
    let start: u64 = s.parse().ok()?;
    if start >= total {
        return None;
    }
    let end = if e.is_empty() {
        total - 1
    } else {
        e.parse::<u64>().ok()?.min(total - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}
