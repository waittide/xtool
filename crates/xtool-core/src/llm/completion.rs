//! OpenAI Chat Completions API client (`<base_url>/chat/completions`).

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
    messages: Vec<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    top_p: Option<f64>,
}

#[derive(Serialize)]
struct Message {
    role: &'static str,
    content: String,
}

#[derive(Deserialize)]
struct Response {
    choices: Vec<Choice>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Choice {
    message: MessageOut,
}

#[derive(Deserialize)]
struct MessageOut {
    content: Option<Content>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Content {
    String(String),
    Parts(Vec<Part>),
}

#[derive(Deserialize)]
struct Part {
    #[serde(default)]
    text: Option<String>,
}

#[derive(Deserialize)]
struct Usage {
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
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
            messages: vec![
                Message {
                    role: "system",
                    content: protocol::build_system(source, target, subtitle_mode),
                },
                Message {
                    role: "user",
                    content: protocol::build_user(&segments),
                },
            ],
            temperature: config.temperature,
            top_p: config.top_p,
        };
        let url = format!("{}/chat/completions", trim_base_url(&config.base_url));
        let parsed: Response =
            fetch(http.post(&url).bearer_auth(&config.api_key), Some(&body)).await?;

        let reply = match parsed
            .choices
            .first()
            .and_then(|c| c.message.content.as_ref())
        {
            Some(Content::String(s)) => s.clone(),
            Some(Content::Parts(parts)) => parts
                .iter()
                .filter_map(|p| p.text.clone())
                .collect::<Vec<_>>()
                .join("\n"),
            None => return Err(LlmError::Parse("missing choices[0].message.content".into())),
        };
        let segments = protocol::parse_reply(&segments, &reply)?;
        let usage = parsed.usage.map_or_else(Default::default, |u| {
            usage_from(u.prompt_tokens, u.completion_tokens)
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
            "messages": [{
                "role": "user",
                "content": [
                    { "type": "image_url", "image_url": { "url": data_url } },
                    { "type": "text", "text": prompt },
                ]
            }],
        });
        if let Some(t) = config.temperature {
            body["temperature"] = serde_json::json!(t);
        }
        let url = format!("{}/chat/completions", trim_base_url(&config.base_url));
        let parsed: Response =
            fetch(http.post(&url).bearer_auth(&config.api_key), Some(&body)).await?;

        match parsed
            .choices
            .first()
            .and_then(|c| c.message.content.as_ref())
        {
            Some(Content::String(s)) => Ok(s.clone()),
            Some(Content::Parts(parts)) => Ok(parts
                .iter()
                .filter_map(|p| p.text.clone())
                .collect::<Vec<_>>()
                .join("\n")),
            None => Ok(String::new()),
        }
    }
}
