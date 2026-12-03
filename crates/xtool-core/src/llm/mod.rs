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

/// LLM provider configuration.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct LlmConfig {
    pub api_style: ApiStyle,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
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
