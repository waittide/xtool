//! Model catalog loaded from embedded `models.json` + direct HuggingFace cache manager.
//!
//! Shares `<data_dir>/models/` with `xtool-asr-engine`, allowing model browsing, downloading
//! (with SSE progress), and cache cleanup in both Web and Desktop modes.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;
use xtool_core::http::EventBus;

pub const MODELS_MANIFEST_JSON: &str = include_str!("../models.json");

#[derive(Debug, Clone, Deserialize)]
pub struct RawManifest {
    pub models: Vec<RawModelEntry>,
    pub vad: RawSimpleModel,
    pub diarize: RawBundleModel,
    #[serde(rename = "diarizeSortformer")]
    pub diarize_sortformer: RawBundleModel,
    #[serde(default)]
    pub ocr: Vec<RawOcrModel>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawOcrModel {
    pub id: String,
    /// "det" | "rec"
    pub role: String,
    pub engine: String,
    #[serde(rename = "detModel", default)]
    pub det_model: Option<String>,
    pub repo: String,
    pub files: Vec<RawFileSpec>,
    #[serde(default)]
    pub ui: Option<RawModelUi>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawSimpleModel {
    pub repo: String,
    pub file: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawBundleModel {
    pub id: String,
    pub repo: String,
    pub files: Vec<String>,
    #[serde(default)]
    pub revision: Option<String>,
    #[serde(default)]
    pub ui: Option<RawModelUi>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawModelEntry {
    pub id: String,
    pub engine: String,
    #[serde(default)]
    pub quantization: Option<String>,
    #[serde(default)]
    pub source: Option<RawModelSource>,
    #[serde(default)]
    pub ui: Option<RawModelUi>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum RawModelSource {
    Hf {
        repo: String,
        files: Vec<RawFileSpec>,
    },
    Whisper {
        #[serde(default)]
        repo: Option<String>,
        #[serde(default)]
        file: Option<String>,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum RawFileSpec {
    Simple(String),
    Mapped {
        path: String,
        #[serde(default)]
        dest: Option<String>,
        #[serde(default)]
        repo: Option<String>,
        #[serde(default)]
        revision: Option<String>,
    },
}

impl RawFileSpec {
    pub fn remote_path(&self) -> &str {
        match self {
            Self::Simple(p) => p,
            Self::Mapped { path, .. } => path,
        }
    }

    pub fn local_name(&self) -> &str {
        match self {
            Self::Simple(p) => p,
            Self::Mapped { path, dest, .. } => dest.as_deref().unwrap_or(path.as_str()),
        }
    }

    pub fn repo_override<'a>(&'a self, default_repo: &'a str) -> &'a str {
        match self {
            Self::Simple(_) => default_repo,
            Self::Mapped { repo, .. } => repo.as_deref().unwrap_or(default_repo),
        }
    }

    pub fn revision(&self) -> &str {
        match self {
            Self::Simple(_) => "main",
            Self::Mapped { revision, .. } => revision.as_deref().unwrap_or("main"),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawModelUi {
    #[serde(default)]
    pub size: Option<String>,
    #[serde(rename = "ramMb", default)]
    pub ram_mb: Option<u64>,
    #[serde(default)]
    pub accuracy: Option<f32>,
    #[serde(default)]
    pub speed: Option<f32>,
    #[serde(rename = "languageSupport", default)]
    pub language_support: Option<serde_json::Value>,
}

pub static MANIFEST: LazyLock<RawManifest> = LazyLock::new(|| {
    serde_json::from_str(MODELS_MANIFEST_JSON).expect("embedded models.json is invalid")
});

#[derive(Debug, Clone, Serialize)]
pub struct ModelInfoView {
    pub id: String,
    pub engine: String,
    pub category: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub det_model: Option<String>,
    pub size_label: Option<String>,
    pub ram_mb: Option<u64>,
    pub accuracy: Option<f32>,
    pub speed: Option<f32>,
    pub downloaded: bool,
    pub disk_bytes: u64,
    pub language_support: Option<serde_json::Value>,
}

fn model_target_path(cache_dir: &Path, entry_id: &str, engine: &str) -> PathBuf {
    if engine == "whisper" {
        cache_dir.join(format!("ggml-{entry_id}.bin"))
    } else {
        cache_dir.join(entry_id)
    }
}

fn dir_or_file_size(path: &Path) -> u64 {
    let Ok(meta) = std::fs::metadata(path) else {
        return 0;
    };
    if meta.is_file() {
        return meta.len();
    }
    if meta.is_dir() {
        let mut total = 0u64;
        if let Ok(entries) = std::fs::read_dir(path) {
            for e in entries.flatten() {
                total += dir_or_file_size(&e.path());
            }
        }
        return total;
    }
    0
}

fn is_model_downloaded(cache_dir: &Path, entry_id: &str, engine: &str) -> (bool, u64) {
    let target = model_target_path(cache_dir, entry_id, engine);
    if !target.exists() {
        return (false, 0);
    }
    let size = dir_or_file_size(&target);
    (size > 0, size)
}

/// Return the full catalog of ASR, diarization, and OCR models with current local cache status.
pub fn list_models(cache_dir: &Path) -> Vec<ModelInfoView> {
    let mut out = Vec::with_capacity(MANIFEST.models.len() + MANIFEST.ocr.len() + 2);
    for m in &MANIFEST.models {
        let (downloaded, disk_bytes) = is_model_downloaded(cache_dir, &m.id, &m.engine);
        out.push(ModelInfoView {
            id: m.id.clone(),
            engine: m.engine.clone(),
            category: "asr".to_string(),
            role: None,
            det_model: None,
            size_label: m.ui.as_ref().and_then(|u| u.size.clone()),
            ram_mb: m.ui.as_ref().and_then(|u| u.ram_mb),
            accuracy: m.ui.as_ref().and_then(|u| u.accuracy),
            speed: m.ui.as_ref().and_then(|u| u.speed),
            downloaded,
            disk_bytes,
            language_support: m.ui.as_ref().and_then(|u| u.language_support.clone()),
        });
    }

    for ocr in &MANIFEST.ocr {
        let (downloaded, disk_bytes) = is_model_downloaded(cache_dir, &ocr.id, &ocr.engine);
        out.push(ModelInfoView {
            id: ocr.id.clone(),
            engine: ocr.engine.clone(),
            category: "ocr".to_string(),
            role: Some(ocr.role.clone()),
            det_model: ocr.det_model.clone(),
            size_label: ocr.ui.as_ref().and_then(|u| u.size.clone()),
            ram_mb: ocr.ui.as_ref().and_then(|u| u.ram_mb),
            accuracy: ocr.ui.as_ref().and_then(|u| u.accuracy),
            speed: ocr.ui.as_ref().and_then(|u| u.speed),
            downloaded,
            disk_bytes,
            language_support: ocr.ui.as_ref().and_then(|u| u.language_support.clone()),
        });
    }

    for bundle in [&MANIFEST.diarize_sortformer, &MANIFEST.diarize] {
        let (downloaded, disk_bytes) = is_model_downloaded(cache_dir, &bundle.id, "diarize");
        out.push(ModelInfoView {
            id: bundle.id.clone(),
            engine: "diarize".to_string(),
            category: "diarize".to_string(),
            role: None,
            det_model: None,
            size_label: bundle.ui.as_ref().and_then(|u| u.size.clone()),
            ram_mb: bundle.ui.as_ref().and_then(|u| u.ram_mb),
            accuracy: bundle.ui.as_ref().and_then(|u| u.accuracy),
            speed: bundle.ui.as_ref().and_then(|u| u.speed),
            downloaded,
            disk_bytes,
            language_support: None,
        });
    }

    out
}

/// Delete a cached model from `<data_dir>/models/`.
pub fn delete_model(cache_dir: &Path, model_id: &str) -> std::io::Result<bool> {
    let engine = MANIFEST
        .models
        .iter()
        .find(|m| m.id == model_id)
        .map(|m| m.engine.as_str())
        .unwrap_or("diarize");
    let target = model_target_path(cache_dir, model_id, engine);
    if !target.exists() {
        return Ok(false);
    }
    if target.is_dir() {
        std::fs::remove_dir_all(&target)?;
    } else {
        std::fs::remove_file(&target)?;
    }
    Ok(true)
}

struct DownloadSpec {
    url: String,
    dest: PathBuf,
}

fn resolve_download_specs(cache_dir: &Path, model_id: &str) -> Result<Vec<DownloadSpec>, String> {
    if let Some(m) = MANIFEST.models.iter().find(|m| m.id == model_id) {
        if m.engine == "whisper" {
            let (repo, file) = match &m.source {
                Some(RawModelSource::Whisper { repo, file }) => (
                    repo.as_deref().unwrap_or("ggerganov/whisper.cpp"),
                    file.clone().unwrap_or_else(|| format!("ggml-{}.bin", m.id)),
                ),
                Some(RawModelSource::Hf { repo, files }) if !files.is_empty() => {
                    (repo.as_str(), files[0].remote_path().to_string())
                }
                _ => ("ggerganov/whisper.cpp", format!("ggml-{}.bin", m.id)),
            };
            let url = format!("https://huggingface.co/{repo}/resolve/main/{file}");
            let dest = cache_dir.join(format!("ggml-{}.bin", m.id));
            return Ok(vec![DownloadSpec { url, dest }]);
        }

        if let Some(RawModelSource::Hf { repo, files }) = &m.source {
            let base_dir = cache_dir.join(&m.id);
            let mut specs = Vec::with_capacity(files.len());
            for f in files {
                let target_repo = f.repo_override(repo);
                let url = format!(
                    "https://huggingface.co/{target_repo}/resolve/{}/{}",
                    f.revision(),
                    f.remote_path()
                );
                let dest = base_dir.join(f.local_name());
                specs.push(DownloadSpec { url, dest });
            }
            return Ok(specs);
        }
        return Err(format!(
            "model '{model_id}' does not declare downloadable files"
        ));
    }

    for bundle in [&MANIFEST.diarize_sortformer, &MANIFEST.diarize] {
        if bundle.id == model_id {
            let rev = bundle.revision.as_deref().unwrap_or("main");
            let base_dir = cache_dir.join(&bundle.id);
            return Ok(bundle
                .files
                .iter()
                .map(|f| DownloadSpec {
                    url: format!("https://huggingface.co/{}/resolve/{rev}/{f}", bundle.repo),
                    dest: base_dir.join(f),
                })
                .collect());
        }
    }

    if let Some(ocr) = MANIFEST.ocr.iter().find(|m| m.id == model_id) {
        let base_dir = cache_dir.join(&ocr.id);
        let mut specs = Vec::with_capacity(ocr.files.len());
        for f in &ocr.files {
            let target_repo = f.repo_override(&ocr.repo);
            let url = format!(
                "https://huggingface.co/{target_repo}/resolve/{}/{}",
                f.revision(),
                f.remote_path()
            );
            let dest = base_dir.join(f.local_name());
            specs.push(DownloadSpec { url, dest });
        }
        return Ok(specs);
    }

    Err(format!("unknown model id: {model_id}"))
}

/// Ensure the OCR recognition model and its paired detection model are present locally,
/// downloading missing files from HuggingFace on demand.
pub async fn ensure_ocr_bundle_paths(
    cache_dir: &Path,
    rec_model_id: &str,
    events: &EventBus,
    cancel: &CancellationToken,
) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let rec_entry = MANIFEST
        .ocr
        .iter()
        .find(|m| m.id == rec_model_id && m.role == "rec")
        .ok_or_else(|| format!("unknown local OCR recognition model: {rec_model_id}"))?;

    let det_id = rec_entry.det_model.as_deref().unwrap_or("ocr-det-v5");
    let det_path = cache_dir.join(det_id).join("det.onnx");
    let rec_dir = cache_dir.join(&rec_entry.id);
    let rec_path = rec_dir.join("rec.onnx");
    let dict_path = rec_dir.join("dict.txt");

    if !det_path.is_file() {
        download_model(
            cache_dir.to_path_buf(),
            det_id.to_string(),
            events.clone(),
            cancel.clone(),
        )
        .await?;
    }
    if !rec_path.is_file() || !dict_path.is_file() {
        download_model(
            cache_dir.to_path_buf(),
            rec_entry.id.clone(),
            events.clone(),
            cancel.clone(),
        )
        .await?;
    }

    Ok((det_path, rec_path, dict_path))
}

/// Download all files for `model_id` from HuggingFace into `cache_dir`, emitting SSE progress.
pub async fn download_model(
    cache_dir: PathBuf,
    model_id: String,
    events: EventBus,
    cancel: CancellationToken,
) -> Result<(), String> {
    let specs = resolve_download_specs(&cache_dir, &model_id)?;
    let total_files = specs.len().max(1);
    let client = reqwest::Client::builder()
        .user_agent("xtool/0.1")
        .build()
        .map_err(|e| e.to_string())?;

    for (idx, spec) in specs.into_iter().enumerate() {
        if cancel.is_cancelled() {
            return Err("download cancelled".into());
        }
        if let Some(parent) = spec.dest.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| e.to_string())?;
        }
        let tmp = PathBuf::from(format!("{}.part", spec.dest.display()));
        let resp = client
            .get(&spec.url)
            .send()
            .await
            .map_err(|e| format!("request failed for {}: {e}", spec.url))?;
        if !resp.status().is_success() {
            return Err(format!("HTTP {} downloading {}", resp.status(), spec.url));
        }
        let content_len = resp.content_length().unwrap_or(0);
        let mut downloaded = 0u64;
        let mut file = tokio::fs::File::create(&tmp)
            .await
            .map_err(|e| e.to_string())?;
        let mut stream = resp.bytes_stream();
        let mut last_pct: i32 = -1;

        while let Some(chunk) = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = tokio::fs::remove_file(&tmp).await;
                return Err("download cancelled".into());
            }
            item = stream.next() => item,
        } {
            let bytes = chunk.map_err(|e| e.to_string())?;
            file.write_all(&bytes).await.map_err(|e| e.to_string())?;
            downloaded += bytes.len() as u64;
            let file_frac = if content_len > 0 {
                (downloaded as f64 / content_len as f64).min(1.0)
            } else {
                0.5
            };
            let overall_pct =
                (((idx as f64 + file_frac) / total_files as f64) * 100.0).round() as i32;
            if overall_pct != last_pct {
                last_pct = overall_pct;
                events.emit(
                    "subtitle",
                    "model_download",
                    serde_json::json!({
                        "model_id": model_id,
                        "progress": overall_pct.clamp(0, 100),
                        "file_index": idx + 1,
                        "total_files": total_files,
                        "status": "downloading",
                    }),
                );
            }
        }
        file.flush().await.map_err(|e| e.to_string())?;
        drop(file);
        tokio::fs::rename(&tmp, &spec.dest)
            .await
            .map_err(|e| e.to_string())?;
    }

    events.emit(
        "subtitle",
        "model_download",
        serde_json::json!({
            "model_id": model_id,
            "progress": 100,
            "status": "completed",
        }),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_parses_and_lists_models() {
        let dir = tempfile::tempdir().unwrap();
        let list = list_models(dir.path());
        assert!(list.len() > 15, "expected ASR + OCR + diarize models");
        assert!(list.iter().any(|m| m.category == "diarize"));
        assert!(
            list.iter()
                .any(|m| m.category == "ocr" && m.id == "ocr-chinese")
        );
        assert!(
            list.iter()
                .any(|m| m.category == "ocr" && m.id == "ocr-det-v5")
        );
    }
}
