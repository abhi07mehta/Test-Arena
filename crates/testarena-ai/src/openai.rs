//! OpenAI-compatible Chat Completions provider.
//!
//! Works with OpenAI itself and with the many servers that speak the same
//! `/chat/completions` protocol (OpenRouter, Groq, Together, vLLM, LM Studio,
//! llama.cpp server, …). Point it elsewhere with [`OpenAiProvider::with_base_url`].

use crate::prompt::{parse_decision, user_prompt, SYSTEM_PROMPT};
use crate::{AgentContext, AgentDecision, ModelError, ModelProvider, Usage, UsageMeter};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

pub const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";

/// Talks to any server implementing the OpenAI Chat Completions API.
pub struct OpenAiProvider {
    client: reqwest::Client,
    api_key: Option<String>,
    model: String,
    base_url: String,
    name: String,
    meter: UsageMeter,
    temperature: Option<f32>,
}

impl OpenAiProvider {
    /// `api_key` may be `None` for local servers that need no authentication.
    pub fn new(api_key: Option<String>, model: impl Into<String>) -> Self {
        let model = model.into();
        Self {
            client: reqwest::Client::new(),
            api_key: api_key.filter(|k| !k.is_empty()),
            meter: UsageMeter::default(),
            name: format!("openai/{model}"),
            model,
            base_url: DEFAULT_BASE_URL.to_string(),
            temperature: Some(0.0),
        }
    }

    /// Use another OpenAI-compatible endpoint, including its version prefix,
    /// e.g. `http://localhost:1234/v1`.
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// Leave `temperature` out of requests. Some reasoning models reject any
    /// value other than their default.
    pub fn without_temperature(mut self) -> Self {
        self.temperature = None;
        self
    }

    /// The URL requests are sent to.
    pub fn endpoint(&self) -> String {
        format!("{}/chat/completions", self.base_url.trim_end_matches('/'))
    }

    /// The JSON body sent for one step. Public so it can be tested without a network.
    pub fn request_body(&self, ctx: &AgentContext) -> ChatRequest {
        ChatRequest {
            model: self.model.clone(),
            temperature: self.temperature,
            messages: vec![
                ChatMessage {
                    role: "system".into(),
                    content: SYSTEM_PROMPT.to_string(),
                },
                ChatMessage {
                    role: "user".into(),
                    content: user_prompt(ctx),
                },
            ],
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ChatRequest {
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    pub messages: Vec<ChatMessage>,
}

#[derive(Debug, Serialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    #[serde(default)]
    choices: Vec<Choice>,
}

#[derive(Debug, Deserialize)]
struct Choice {
    message: ResponseMessage,
}

#[derive(Debug, Deserialize)]
struct ResponseMessage {
    #[serde(default)]
    content: Option<Content>,
    #[serde(default)]
    refusal: Option<String>,
}

/// Servers return content either as a plain string or as a list of parts.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Content {
    Text(String),
    Parts(Vec<ContentPart>),
}

#[derive(Debug, Deserialize)]
struct ContentPart {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    text: Option<String>,
}

/// Extract the assistant text from a Chat Completions response.
fn response_text(body: &str) -> Result<String, ModelError> {
    let parsed: ChatResponse = serde_json::from_str(body)
        .map_err(|e| ModelError::InvalidResponse(format!("unexpected API response: {e}")))?;
    let message = parsed
        .choices
        .into_iter()
        .next()
        .ok_or_else(|| ModelError::InvalidResponse("response had no choices".into()))?
        .message;
    let text = match message.content {
        Some(Content::Text(t)) => t,
        Some(Content::Parts(parts)) => parts
            .into_iter()
            .filter(|p| p.kind == "text" || p.kind == "output_text")
            .filter_map(|p| p.text)
            .collect::<Vec<_>>()
            .join("\n"),
        None => String::new(),
    };
    if text.trim().is_empty() {
        return Err(match message.refusal {
            Some(r) => ModelError::InvalidResponse(format!("model refused: {r}")),
            None => ModelError::InvalidResponse("response had no text content".into()),
        });
    }
    Ok(text)
}

/// Prompt and completion tokens reported in a response, or zeros.
fn response_usage(body: &str) -> (u64, u64) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return (0, 0);
    };
    let u = v.get("usage");
    let n = |k: &str| {
        u.and_then(|u| u.get(k))
            .and_then(|x| x.as_u64())
            .unwrap_or(0)
    };
    (n("prompt_tokens"), n("completion_tokens"))
}

#[async_trait]
impl ModelProvider for OpenAiProvider {
    fn name(&self) -> &str {
        &self.name
    }

    async fn next_decision(&self, ctx: &AgentContext) -> Result<AgentDecision, ModelError> {
        let mut request = self
            .client
            .post(self.endpoint())
            .json(&self.request_body(ctx));
        if let Some(key) = &self.api_key {
            request = request.bearer_auth(key);
        }
        let response = request
            .send()
            .await
            .map_err(|e| ModelError::Request(e.to_string()))?;

        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|e| ModelError::Request(e.to_string()))?;
        if !status.is_success() {
            return Err(ModelError::Request(format!("HTTP {status}: {body}")));
        }
        let (input, output) = response_usage(&body);
        self.meter.record(input, output);
        parse_decision(&response_text(&body)?)
    }

    fn usage(&self) -> Usage {
        self.meter.total()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Verdict};

    fn ctx() -> AgentContext {
        AgentContext {
            goal: "Open pricing".into(),
            url: "http://localhost/".into(),
            snapshot: "- link \"Pricing\"".into(),
            history: vec![],
            events: vec![],
            explore: false,
            persona: None,
        }
    }

    #[test]
    fn reads_token_usage() {
        let body = r#"{"usage":{"prompt_tokens":12,"completion_tokens":3}}"#;
        assert_eq!(response_usage(body), (12, 3));
        assert_eq!(response_usage("not json"), (0, 0));
    }

    #[test]
    fn request_body_has_system_and_user_messages() {
        let p = OpenAiProvider::new(Some("key".into()), "gpt-test");
        let body = serde_json::to_value(p.request_body(&ctx())).unwrap();
        assert_eq!(body["model"], "gpt-test");
        assert_eq!(body["temperature"], 0.0);
        assert_eq!(body["messages"][0]["role"], "system");
        assert!(body["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("Test-Arena"));
        assert_eq!(body["messages"][1]["role"], "user");
        assert!(body["messages"][1]["content"]
            .as_str()
            .unwrap()
            .contains("Open pricing"));
        assert_eq!(p.name(), "openai/gpt-test");
    }

    #[test]
    fn temperature_can_be_omitted() {
        let p = OpenAiProvider::new(None, "o-test").without_temperature();
        let body = serde_json::to_value(p.request_body(&ctx())).unwrap();
        assert!(body.get("temperature").is_none());
    }

    #[test]
    fn endpoint_joins_base_url() {
        let p = OpenAiProvider::new(None, "m");
        assert_eq!(p.endpoint(), "https://api.openai.com/v1/chat/completions");
        let p = p.with_base_url("http://localhost:1234/v1/");
        assert_eq!(p.endpoint(), "http://localhost:1234/v1/chat/completions");
    }

    #[test]
    fn empty_key_counts_as_none() {
        let p = OpenAiProvider::new(Some(String::new()), "m");
        assert!(p.api_key.is_none());
    }

    #[test]
    fn extracts_string_content() {
        let body = r#"{"id":"c1","object":"chat.completion","choices":[{"index":0,"message":{"role":"assistant","content":"{\"decision\":\"act\",\"action\":{\"type\":\"click\",\"element\":\"e2\"},\"reason\":\"go\"}"},"finish_reason":"stop"}]}"#;
        let decision = parse_decision(&response_text(body).unwrap()).unwrap();
        assert_eq!(
            decision,
            AgentDecision::Act {
                action: Action::Click {
                    element: "e2".into()
                },
                reason: "go".into()
            }
        );
    }

    #[test]
    fn extracts_content_parts() {
        let body = r#"{"choices":[{"message":{"role":"assistant","content":[{"type":"text","text":"{\"decision\":\"finish\",\"verdict\":\"pass\",\"reason\":\"ok\"}"}]}}]}"#;
        let decision = parse_decision(&response_text(body).unwrap()).unwrap();
        assert!(matches!(
            decision,
            AgentDecision::Finish {
                verdict: Verdict::Pass,
                ..
            }
        ));
    }

    #[test]
    fn missing_or_empty_content_is_an_error() {
        assert!(response_text(r#"{"choices":[]}"#).is_err());
        assert!(response_text(r#"{"choices":[{"message":{"content":null}}]}"#).is_err());
        let err = response_text(r#"{"choices":[{"message":{"content":null,"refusal":"no"}}]}"#)
            .unwrap_err()
            .to_string();
        assert!(err.contains("refused"));
    }
}
