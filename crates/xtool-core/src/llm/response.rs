//! OpenAI Responses API client (`<base_url>/responses`).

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
    instructions: String,
    input: Vec<InputMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    top_p: Option<f64>,
}

#[derive(Serialize)]
struct InputMessage {
    role: &'static str,
    content: String,
}

#[derive(Deserialize)]
struct Response {
    output: Vec<OutputItem>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct OutputItem {
    #[serde(rename = "type")]
    kind: String,
    content: Option<Vec<ContentPart>>,
}

#[derive(Deserialize)]
struct ContentPart {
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
            instructions: protocol::build_system(source, target, subtitle_mode),
            input: vec![InputMessage {
                role: "user",
                content: protocol::build_user(&segments),
            }],
            temperature: config.temperature,
            top_p: config.top_p,
        };
        let url = format!("{}/responses", trim_base_url(&config.base_url));
        let parsed: Response =
            fetch(http.post(&url).bearer_auth(&config.api_key), Some(&body)).await?;

        let reply = parsed
            .output
            .iter()
            .filter(|o| o.kind == "message")
            .filter_map(|o| o.content.as_ref())
            .flatten()
            .filter(|p| matches!(p.kind.as_str(), "output_text" | "text"))
            .filter_map(|p| p.text.clone())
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
        let parsed: crate::llm::ModelsResponse =
            fetch(http.get(&url).bearer_auth(&config.api_key), None::<&()>).await?;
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
        let data_url = format!("data:{mime_type};base64,{image_base64}");
        let mut body = serde_json::json!({
            "model": config.model,
            "input": [{
                "role": "user",
                "content": [
                    { "type": "input_image", "image_url": data_url },
                    { "type": "input_text", "text": prompt }
                ]
            }]
        });
        if let Some(t) = config.temperature {
            body["temperature"] = serde_json::json!(t);
        }
        let url = format!("{}/responses", trim_base_url(&config.base_url));
        let parsed: Response =
            fetch(http.post(&url).bearer_auth(&config.api_key), Some(&body)).await?;

        Ok(parsed
            .output
            .iter()
            .filter(|o| o.kind == "message")
            .filter_map(|o| o.content.as_ref())
            .flatten()
            .filter(|p| matches!(p.kind.as_str(), "output_text" | "text"))
            .filter_map(|p| p.text.clone())
            .collect::<Vec<_>>()
            .join("\n"))
    }
}
