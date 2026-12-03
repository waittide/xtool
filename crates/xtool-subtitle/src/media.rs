//! FFmpeg media probing, audio extraction/chunking, and HTTP Range streaming for media playback.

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

use crate::model::MediaMetadata;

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
    codec_type: Option<String>,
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
