//! Global application configuration persisted in `<data_dir>/config.toml`.
//!
//! Includes LLM providers, Cloud ASR providers, and backend-persisted UI preferences
//! so desktop clients running on ephemeral loopback ports never lose user state on restart.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::llm::{ApiStyle, LlmConfig};
use crate::persist::atomic_write;

/// Reusable LLM connection source (AstrBot-style provider source template).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct LlmSourceConfig {
    pub api_style: ApiStyle,
    pub base_url: String,
    pub api_key: String,
    #[serde(default)]
    pub temperature: Option<f64>,
    #[serde(default)]
    pub top_p: Option<f64>,
    #[serde(default)]
    pub top_k: Option<u16>,
}

/// OpenAI-compatible Cloud ASR provider configuration.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct AsrProviderConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    #[serde(default)]
    pub prompt: Option<String>,
}

/// Persisted UI and workflow preferences (stored server-side to survive desktop port changes).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct UiPreferences {
    /// "system" | "light" | "dark"
    pub theme: String,
    /// "zh-CN" | "en"
    pub locale: String,
    /// Last active tool route ("home" | "translate" | "subtitle" | "settings")
    pub last_tool: String,
    pub sidebar_collapsed: bool,
    pub translate_sidebar_collapsed: bool,
    pub default_llm_provider: String,
    pub default_asr_provider: String,
    pub default_local_asr_model: String,
    pub default_local_ocr_model: String,
    pub default_remote_ocr_provider: String,
    /// Subtitle export content mode: source_only | target_only | source_then_target | target_then_source
    pub subtitle_export_mode: String,
    /// Subtitle export format: srt | vtt | ass | txt
    pub subtitle_export_format: String,
    /// In-video subtitle preview mode: off | source | translation | bilingual
    pub subtitle_overlay_mode: String,
    /// Normalized in-video subtitle X position (0.0..=1.0)
    pub subtitle_overlay_x: f64,
    /// Normalized in-video subtitle Y position (0.0..=1.0)
    pub subtitle_overlay_y: f64,
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            theme: "system".to_string(),
            locale: "zh-CN".to_string(),
            last_tool: "home".to_string(),
            sidebar_collapsed: false,
            translate_sidebar_collapsed: false,
            default_llm_provider: String::new(),
            default_asr_provider: String::new(),
            default_local_asr_model: "sense-voice".to_string(),
            default_local_ocr_model: "ocr-chinese".to_string(),
            default_remote_ocr_provider: String::new(),
            subtitle_export_mode: "source_then_target".to_string(),
            subtitle_export_format: "srt".to_string(),
            subtitle_overlay_mode: "bilingual".to_string(),
            subtitle_overlay_x: 0.5,
            subtitle_overlay_y: 0.88,
        }
    }
}

/// Optional `[server]` section in `<data_dir>/config.toml` for `xtool serve`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct ServerFileConfig {
    /// Optional access password (required when binding a non-loopback address)
    pub password: Option<String>,
    /// Path or binary name for ffmpeg
    pub ffmpeg_bin: String,
    /// Optional external frontend dist directory overriding embedded assets
    pub web_dir: Option<PathBuf>,
    /// Explicit allowed CORS origins (cross-origin requests are denied by default)
    pub cors_allow_origins: Vec<String>,
}

impl Default for ServerFileConfig {
    fn default() -> Self {
        Self {
            password: None,
            ffmpeg_bin: "ffmpeg".to_string(),
            web_dir: None,
            cors_allow_origins: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct AppConfig {
    pub server: ServerFileConfig,
    pub llm_sources: BTreeMap<String, LlmSourceConfig>,
    pub llm_providers: BTreeMap<String, LlmConfig>,
    pub asr_providers: BTreeMap<String, AsrProviderConfig>,
    pub preferences: UiPreferences,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to access config file {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to parse config file {path}: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("failed to serialize config: {0}")]
    Serialize(#[from] toml::ser::Error),
}

impl AppConfig {
    pub fn load_or_default(path: &Path) -> Result<Self, ConfigError> {
        match std::fs::read_to_string(path) {
            Ok(raw) => toml::from_str(&raw).map_err(|source| ConfigError::Parse {
                path: path.to_path_buf(),
                source,
            }),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(ConfigError::Io {
                path: path.to_path_buf(),
                source,
            }),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        let text = toml::to_string_pretty(self)?;
        atomic_write(path, &text).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::ApiStyle;

    #[test]
    fn config_roundtrip_and_default_missing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");

        let empty = AppConfig::load_or_default(&path).unwrap();
        assert!(empty.llm_providers.is_empty());
        assert_eq!(empty.server.ffmpeg_bin, "ffmpeg");
        assert!(empty.server.password.is_none());
        assert_eq!(empty.preferences.subtitle_export_mode, "source_then_target");

        let mut cfg = empty;
        cfg.server.password = Some("secret-pass".into());
        cfg.server.cors_allow_origins = vec!["https://example.com".into()];
        cfg.llm_providers.insert(
            "openai".into(),
            LlmConfig {
                api_style: ApiStyle::Completion,
                base_url: "https://api.openai.com/v1".into(),
                api_key: "sk-test".into(),
                model: "gpt-4o-mini".into(),
                source_id: None,
                capabilities: Default::default(),
                temperature: Some(0.2),
                top_p: None,
                top_k: None,
            },
        );
        cfg.asr_providers.insert(
            "whisper-api".into(),
            AsrProviderConfig {
                base_url: "https://api.openai.com/v1".into(),
                api_key: "sk-test".into(),
                model: "whisper-1".into(),
                prompt: None,
            },
        );
        cfg.preferences.theme = "dark".into();
        cfg.save(&path).unwrap();

        let reloaded = AppConfig::load_or_default(&path).unwrap();
        assert_eq!(reloaded.server.password.as_deref(), Some("secret-pass"));
        assert_eq!(
            reloaded.server.cors_allow_origins,
            vec!["https://example.com"]
        );
        assert_eq!(reloaded.llm_providers["openai"].model, "gpt-4o-mini");
        assert_eq!(reloaded.asr_providers["whisper-api"].model, "whisper-1");
        assert_eq!(reloaded.preferences.theme, "dark");
    }
}
