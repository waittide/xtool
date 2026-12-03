//! Anthropic Messages API client (`<base_url>/messages`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::language::Language;
use crate::llm::{
    LlmConfig, LlmError, LlmResponse, StyleClient, fetch, protocol, trim_base_url, usage_from,
};

pub(crate) struct Client;

#[derive(Serialize)]
struct Request {
    model: String,
    max_tokens: u32,
    system: String,
    messages: Vec<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    top_p: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    top_k: Option<u16>,
}

#[derive(Serialize)]
struct Message {
    role: &'static str,
    content: String,
}

#[derive(Deserialize)]
struct Response {
    content: Vec<ContentBlock>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct ContentBlock {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
}

impl StyleClient for Client {
    async fn translate(
        &self,
        config: &LlmConfig,
        http: &reqwest::Client,
        source: Language,
        target: Language,
        segments: BTreeMap<u64, String>,
        subtitle_mode: bool,
    ) -> Result<LlmResponse, LlmError> {
        let body = Request {
            model: config.model.clone(),
            max_tokens: protocol::estimate_max_tokens(&segments),
            system: protocol::build_system(source, target, subtitle_mode),
            messages: vec![Message {
                role: "user",
                content: protocol::build_user(&segments),
            }],
            temperature: config.temperature,
            top_p: config.top_p,
            top_k: config.top_k,
        };
        let url = format!("{}/messages", trim_base_url(&config.base_url));
        let parsed: Response = fetch(
            http.post(&url)
                .header("x-api-key", &config.api_key)
                .header("anthropic-version", "2023-06-01"),
            Some(&body),
        )
        .await?;

        let reply = parsed
            .content
            .iter()
            .filter(|b| b.kind == "text")
            .filter_map(|b| b.text.clone())
            .collect::<Vec<_>>()
            .join("\n");
        let segments = protocol::parse_reply(&segments, &reply)?;
        let usage = parsed.usage.map_or_else(Default::default, |u| {
            usage_from(u.input_tokens, u.output_tokens)
        });
        Ok(LlmResponse { segments, usage })
    }

    async fn models(
        &self,
        config: &LlmConfig,
        http: &reqwest::Client,
    ) -> Result<Vec<String>, LlmError> {
        let url = format!("{}/models", trim_base_url(&config.base_url));
        let parsed: crate::llm::ModelsResponse = fetch(
            http.get(&url)
                .header("x-api-key", &config.api_key)
                .header("anthropic-version", "2023-06-01"),
            None::<&()>,
        )
        .await?;
        Ok(parsed.data.into_iter().map(|m| m.id).collect())
    }

    async fn ocr_image(
        &self,
        config: &LlmConfig,
        http: &reqwest::Client,
        image_base64: &str,
        mime_type: &str,
        prompt: &str,
    ) -> Result<String, LlmError> {
        let mut body = serde_json::json!({
            "model": config.model,
            "max_tokens": 512,
            "messages": [{
                "role": "user",
                "content": [
                    {
                        "type": "image",
                        "source": {
                            "type": "base64",
                            "media_type": mime_type,
                            "data": image_base64
                        }
                    },
                    { "type": "text", "text": prompt }
                ]
            }]
        });
        if let Some(t) = config.temperature {
            body["temperature"] = serde_json::json!(t);
        }
        let url = format!("{}/messages", trim_base_url(&config.base_url));
        let parsed: Response = fetch(
            http.post(&url)
                .header("x-api-key", &config.api_key)
                .header("anthropic-version", "2023-06-01"),
            Some(&body),
        )
        .await?;

        Ok(parsed
            .content
            .iter()
            .filter(|b| b.kind == "text")
            .filter_map(|b| b.text.clone())
            .collect::<Vec<_>>()
            .join("\n"))
    }
}
