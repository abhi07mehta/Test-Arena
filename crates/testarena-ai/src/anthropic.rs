//! Anthropic Messages API provider (Claude models).

use crate::prompt::{parse_decision, user_prompt, SYSTEM_PROMPT};
use crate::{AgentContext, AgentDecision, ModelError, ModelProvider};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

pub const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";
const API_VERSION: &str = "2023-06-01";

/// Talks to Claude through the Anthropic Messages API.
pub struct AnthropicProvider {
    client: reqwest::Client,
    api_key: String,
    model: String,
    base_url: String,
    name: String,
    max_tokens: u32,
}

impl AnthropicProvider {
    pub fn new(api_key: impl Into<String>, model: impl Into<String>) -> Self {
        let model = model.into();
        Self {
            client: reqwest::Client::new(),
            api_key: api_key.into(),
            name: format!("anthropic/{model}"),
            model,
            base_url: DEFAULT_BASE_URL.to_string(),
            max_tokens: 1024,
        }
    }

    /// Point at a different endpoint (a proxy or a test server).
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// The JSON body sent for one step. Public so it can be tested without a network.
    pub fn request_body(&self, ctx: &AgentContext) -> MessagesRequest {
        MessagesRequest {
            model: self.model.clone(),
            max_tokens: self.max_tokens,
            temperature: 0.0,
            system: SYSTEM_PROMPT.to_string(),
            messages: vec![Message {
                role: "user".into(),
                content: user_prompt(ctx),
            }],
        }
    }
}

#[derive(Debug, Serialize)]
pub struct MessagesRequest {
    pub model: String,
    pub max_tokens: u32,
    pub temperature: f32,
    pub system: String,
    pub messages: Vec<Message>,
}

#[derive(Debug, Serialize)]
pub struct Message {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Deserialize)]
struct MessagesResponse {
    content: Vec<ContentBlock>,
}

#[derive(Debug, Deserialize)]
struct ContentBlock {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: Option<String>,
}

/// Join the text blocks of a Messages API response.
fn response_text(body: &str) -> Result<String, ModelError> {
    let parsed: MessagesResponse = serde_json::from_str(body)
        .map_err(|e| ModelError::InvalidResponse(format!("unexpected API response: {e}")))?;
    let text: String = parsed
        .content
        .into_iter()
        .filter(|b| b.kind == "text")
        .filter_map(|b| b.text)
        .collect::<Vec<_>>()
        .join("\n");
    if text.is_empty() {
        return Err(ModelError::InvalidResponse(
            "response had no text content".into(),
        ));
    }
    Ok(text)
}

#[async_trait]
impl ModelProvider for AnthropicProvider {
    fn name(&self) -> &str {
        &self.name
    }

    async fn next_decision(&self, ctx: &AgentContext) -> Result<AgentDecision, ModelError> {
        let url = format!("{}/v1/messages", self.base_url.trim_end_matches('/'));
        let response = self
            .client
            .post(url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", API_VERSION)
            .json(&self.request_body(ctx))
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
        parse_decision(&response_text(&body)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Verdict;

    #[test]
    fn request_body_has_model_system_and_page() {
        let p = AnthropicProvider::new("key", "claude-test");
        let ctx = AgentContext {
            goal: "Open pricing".into(),
            url: "http://localhost/".into(),
            snapshot: "- link \"Pricing\"".into(),
            history: vec![],
            events: vec![],
            explore: false,
        };
        let body = serde_json::to_value(p.request_body(&ctx)).unwrap();
        assert_eq!(body["model"], "claude-test");
        assert_eq!(body["temperature"], 0.0);
        assert!(body["system"].as_str().unwrap().contains("Test-Arena"));
        assert!(body["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("Open pricing"));
        assert_eq!(p.name(), "anthropic/claude-test");
    }

    #[test]
    fn extracts_text_from_response() {
        let body = r#"{"id":"msg_1","type":"message","role":"assistant","content":[{"type":"text","text":"{\"decision\":\"finish\",\"verdict\":\"pass\",\"reason\":\"done\"}"}],"stop_reason":"end_turn"}"#;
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
    fn empty_content_is_an_error() {
        assert!(response_text(r#"{"content":[]}"#).is_err());
    }
}
