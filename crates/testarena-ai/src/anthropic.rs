//! Anthropic Messages API provider (Claude models).

use crate::prompt::{parse_decision, user_prompt, SYSTEM_PROMPT};
use crate::{AgentContext, AgentDecision, ModelError, ModelProvider, Usage, UsageMeter};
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
    meter: UsageMeter,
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
            // Current models think before answering; leave room for that.
            max_tokens: 16_000,
            meter: UsageMeter::default(),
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
    // No sampling parameters: current Claude models reject them.
    pub max_tokens: u32,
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
    #[serde(default)]
    content: Vec<ContentBlock>,
    #[serde(default)]
    stop_reason: Option<String>,
    #[serde(default)]
    usage: ApiUsage,
}

#[derive(Debug, Default, Deserialize)]
struct ApiUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: Option<u64>,
    #[serde(default)]
    cache_read_input_tokens: Option<u64>,
}

impl ApiUsage {
    /// All prompt tokens, cached or not.
    fn input(&self) -> u64 {
        self.input_tokens
            + self.cache_creation_input_tokens.unwrap_or(0)
            + self.cache_read_input_tokens.unwrap_or(0)
    }
}

#[derive(Debug, Deserialize)]
struct ContentBlock {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: Option<String>,
}

/// Parse a Messages API response.
fn parse_response(body: &str) -> Result<MessagesResponse, ModelError> {
    serde_json::from_str(body)
        .map_err(|e| ModelError::InvalidResponse(format!("unexpected API response: {e}")))
}

/// Join the text blocks of a Messages API response.
#[cfg(test)]
fn response_text(body: &str) -> Result<String, ModelError> {
    text_of(parse_response(body)?)
}

fn text_of(parsed: MessagesResponse) -> Result<String, ModelError> {
    if parsed.stop_reason.as_deref() == Some("refusal") {
        return Err(ModelError::InvalidResponse(
            "the model declined to continue (stop_reason: refusal)".into(),
        ));
    }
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
        let parsed = parse_response(&body)?;
        self.meter
            .record(parsed.usage.input(), parsed.usage.output_tokens);
        parse_decision(&text_of(parsed)?)
    }

    fn usage(&self) -> Usage {
        self.meter.total()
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
            persona: None,
        };
        let body = serde_json::to_value(p.request_body(&ctx)).unwrap();
        assert_eq!(body["model"], "claude-test");
        assert!(body.get("temperature").is_none());
        assert_eq!(body["max_tokens"], 16_000);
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
    fn counts_all_prompt_tokens() {
        let r = parse_response(r#"{"content":[],"usage":{"input_tokens":10,"output_tokens":5,"cache_read_input_tokens":100,"cache_creation_input_tokens":20}}"#).unwrap();
        assert_eq!((r.usage.input(), r.usage.output_tokens), (130, 5));
    }

    #[test]
    fn refusals_are_reported() {
        let err = response_text(r#"{"content":[],"stop_reason":"refusal"}"#).unwrap_err();
        assert!(err.to_string().contains("refusal"));
    }

    #[test]
    fn empty_content_is_an_error() {
        assert!(response_text(r#"{"content":[]}"#).is_err());
    }
}
