//! Unified multi-protocol LLM client supporting:
//! - Anthropic Messages (`<base_url>/messages`)
//! - OpenAI Responses (`<base_url>/responses`)
//! - OpenAI Chat Completions (`<base_url>/chat/completions`)

mod completion;
mod message;
pub mod protocol;
mod response;

use std::collections::BTreeMap;
use std::time::Duration;

use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::language::Language;

const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(300);

/// LLM API wire protocol style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ApiStyle {
    /// Anthropic Messages: `<base_url>/messages`
    Message,
    /// OpenAI Responses: `<base_url>/responses`
    Response,
    /// OpenAI Chat Completions: `<base_url>/chat/completions`
    Completion,
}

/// Declared capabilities of a configured LLM model instance (AstrBot-style capability tags).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct LlmCapabilities {
    /// Text chat / translation
    pub text: bool,
    /// Image / vision input (enables remote Vision LLM subtitle OCR)
    pub vision: bool,
    /// Audio input
    pub audio: bool,
    /// Reasoning / thinking model
    pub reasoning: bool,
}

impl Default for LlmCapabilities {
    fn default() -> Self {
        Self {
            text: true,
            vision: false,
            audio: false,
            reasoning: false,
        }
    }
}

/// LLM provider configuration (a concrete enabled model instance).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct LlmConfig {
    pub api_style: ApiStyle,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(default)]
    pub capabilities: LlmCapabilities,
    #[serde(default)]
    pub temperature: Option<f64>,
    #[serde(default)]
    pub top_p: Option<f64>,
    #[serde(default)]
    pub top_k: Option<u16>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct LlmUsage {
    pub input: u64,
    pub output: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LlmResponse {
    pub segments: BTreeMap<u64, String>,
    pub usage: LlmUsage,
}

#[derive(Debug, Error)]
pub enum LlmError {
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("API returned {status}: {body}")]
    Api { status: StatusCode, body: String },
    #[error("failed to parse model response: {0}")]
    Parse(String),
    #[error("request timed out")]
    Timeout,
}

pub(crate) trait StyleClient: Send + Sync {
    async fn translate(
        &self,
        config: &LlmConfig,
        http: &reqwest::Client,
        source: Language,
        target: Language,
        segments: BTreeMap<u64, String>,
        subtitle_mode: bool,
    ) -> Result<LlmResponse, LlmError>;

    async fn models(
        &self,
        config: &LlmConfig,
        http: &reqwest::Client,
    ) -> Result<Vec<String>, LlmError>;

    async fn ocr_image(
        &self,
        config: &LlmConfig,
        http: &reqwest::Client,
        image_base64: &str,
        mime_type: &str,
        prompt: &str,
    ) -> Result<String, LlmError>;
}

pub(crate) enum ApiClient {
    Message(message::Client),
    Response(response::Client),
    Completion(completion::Client),
}

impl ApiClient {
    async fn translate(
        &self,
        config: &LlmConfig,
        http: &reqwest::Client,
        source: Language,
        target: Language,
        segments: BTreeMap<u64, String>,
        subtitle_mode: bool,
    ) -> Result<LlmResponse, LlmError> {
        match self {
            ApiClient::Message(c) => {
                c.translate(config, http, source, target, segments, subtitle_mode)
                    .await
            }
            ApiClient::Response(c) => {
                c.translate(config, http, source, target, segments, subtitle_mode)
                    .await
            }
            ApiClient::Completion(c) => {
                c.translate(config, http, source, target, segments, subtitle_mode)
                    .await
            }
        }
    }

    async fn models(
        &self,
        config: &LlmConfig,
        http: &reqwest::Client,
    ) -> Result<Vec<String>, LlmError> {
        match self {
            ApiClient::Message(c) => c.models(config, http).await,
            ApiClient::Response(c) => c.models(config, http).await,
            ApiClient::Completion(c) => c.models(config, http).await,
        }
    }

    async fn ocr_image(
        &self,
        config: &LlmConfig,
        http: &reqwest::Client,
        image_base64: &str,
        mime_type: &str,
        prompt: &str,
    ) -> Result<String, LlmError> {
        match self {
            ApiClient::Message(c) => {
                c.ocr_image(config, http, image_base64, mime_type, prompt)
                    .await
            }
            ApiClient::Response(c) => {
                c.ocr_image(config, http, image_base64, mime_type, prompt)
                    .await
            }
            ApiClient::Completion(c) => {
                c.ocr_image(config, http, image_base64, mime_type, prompt)
                    .await
            }
        }
    }
}

pub struct LlmClient {
    config: LlmConfig,
    http: reqwest::Client,
    style: ApiClient,
}

#[derive(Deserialize)]
pub(crate) struct ModelsResponse {
    pub(crate) data: Vec<ModelEntry>,
}

#[derive(Deserialize)]
pub(crate) struct ModelEntry {
    pub(crate) id: String,
}

impl LlmClient {
    pub fn new(config: LlmConfig) -> Self {
        let http = reqwest::Client::builder()
            .timeout(DEFAULT_REQUEST_TIMEOUT)
            .build()
            .expect("failed to build reqwest client");
        let style = match config.api_style {
            ApiStyle::Message => ApiClient::Message(message::Client),
            ApiStyle::Response => ApiClient::Response(response::Client),
            ApiStyle::Completion => ApiClient::Completion(completion::Client),
        };
        Self {
            config,
            http,
            style,
        }
    }

    pub async fn translate(
        &self,
        source: Language,
        target: Language,
        segments: BTreeMap<u64, String>,
        timeout: Option<Duration>,
    ) -> Result<LlmResponse, LlmError> {
        self.translate_with_mode(source, target, segments, false, timeout)
            .await
    }

    pub async fn translate_with_mode(
        &self,
        source: Language,
        target: Language,
        segments: BTreeMap<u64, String>,
        subtitle_mode: bool,
        timeout: Option<Duration>,
    ) -> Result<LlmResponse, LlmError> {
        if segments.is_empty() {
            return Err(LlmError::Parse("empty segment batch".into()));
        }
        let fut = self.style.translate(
            &self.config,
            &self.http,
            source,
            target,
            segments,
            subtitle_mode,
        );
        match timeout {
            Some(t) => tokio::time::timeout(t, fut)
                .await
                .map_err(|_| LlmError::Timeout)?,
            None => fut.await,
        }
    }

    pub async fn models(&self) -> Result<Vec<String>, LlmError> {
        self.style.models(&self.config, &self.http).await
    }

    /// Transcribe subtitle text from an image frame using a multimodal Vision LLM.
    pub async fn ocr_image(
        &self,
        image_bytes: &[u8],
        mime_type: &str,
        language_hint: Option<&str>,
        timeout: Option<Duration>,
    ) -> Result<String, LlmError> {
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::STANDARD.encode(image_bytes);
        let lang_clause = match language_hint.map(str::trim) {
            Some(l) if !l.is_empty() && l != "auto" => {
                format!(" Expected subtitle language: {l}.")
            }
            _ => String::new(),
        };
        let prompt = format!(
            "Extract ONLY the subtitle text visible in this image verbatim.{lang_clause} Preserve intentional line breaks between subtitle lines. Output nothing else (no markdown fences, no commentary). If there is no subtitle text in the image, output an empty string."
        );
        let fut = self
            .style
            .ocr_image(&self.config, &self.http, &b64, mime_type, &prompt);
        let raw = match timeout {
            Some(t) => tokio::time::timeout(t, fut)
                .await
                .map_err(|_| LlmError::Timeout)??,
            None => fut.await?,
        };
        Ok(clean_vlm_ocr_output(&raw))
    }
}

fn clean_vlm_ocr_output(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("none")
        || trimmed.eq_ignore_ascii_case("empty")
        || trimmed == "\"\""
        || trimmed == "''"
    {
        return String::new();
    }
    trimmed
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim()
        .to_string()
}

pub(crate) fn trim_base_url(base_url: &str) -> &str {
    base_url.trim().trim_end_matches('/')
}

pub(crate) fn usage_from(input: Option<u64>, output: Option<u64>) -> LlmUsage {
    LlmUsage {
        input: input.unwrap_or(0),
        output: output.unwrap_or(0),
    }
}

pub(crate) async fn fetch<T: for<'de> Deserialize<'de>>(
    req: reqwest::RequestBuilder,
    body: Option<&impl Serialize>,
) -> Result<T, LlmError> {
    let req = match body {
        Some(b) => req.json(b),
        None => req,
    };
    let resp = req.send().await?;
    let status = resp.status();
    let text = resp.text().await?;
    if !status.is_success() {
        return Err(LlmError::Api { status, body: text });
    }
    serde_json::from_str(&text).map_err(|err| LlmError::Parse(format!("{err}: {text}")))
}
