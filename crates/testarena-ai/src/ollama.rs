//! Ollama provider for fully local models.
//!
//! Uses Ollama's native `/api/chat` endpoint with `format: "json"`, which
//! constrains the model to emit a JSON object: a big reliability win for
//! small local models.

use crate::prompt::{parse_decision, user_prompt, SYSTEM_PROMPT};
use crate::{AgentContext, AgentDecision, ModelError, ModelProvider, Usage, UsageMeter};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

pub const DEFAULT_BASE_URL: &str = "http://localhost:11434";

/// Talks to a local (or self-hosted) Ollama server.
pub struct OllamaProvider {
    client: reqwest::Client,
    model: String,
    base_url: String,
    name: String,
    meter: UsageMeter,
}

impl OllamaProvider {
    pub fn new(model: impl Into<String>) -> Self {
        let model = model.into();
        Self {
            client: reqwest::Client::new(),
            meter: UsageMeter::default(),
            name: format!("ollama/{model}"),
            model,
            base_url: DEFAULT_BASE_URL.to_string(),
        }
    }

    /// Use another server. Accepts the forms Ollama's own `OLLAMA_HOST`
    /// accepts: `http://host:port`, `host:port`, or `host`.
    pub fn with_base_url(mut self, base_url: impl AsRef<str>) -> Self {
        self.base_url = normalize_host(base_url.as_ref());
        self
    }

    /// The URL requests are sent to.
    pub fn endpoint(&self) -> String {
        format!("{}/api/chat", self.base_url.trim_end_matches('/'))
    }

    /// The JSON body sent for one step. Public so it can be tested without a network.
    pub fn request_body(&self, ctx: &AgentContext) -> ChatRequest {
        ChatRequest {
            model: self.model.clone(),
            stream: false,
            format: "json".into(),
            options: Options { temperature: 0.0 },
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

/// Turn an `OLLAMA_HOST`-style value into a base URL.
fn normalize_host(host: &str) -> String {
    let host = host.trim().trim_end_matches('/');
    let with_scheme = if host.contains("://") {
        host.to_string()
    } else {
        format!("http://{host}")
    };
    // `0.0.0.0` is a listen address; connect to loopback instead.
    let with_scheme = with_scheme.replacen("://0.0.0.0", "://127.0.0.1", 1);
    // Add Ollama's default port when none is given.
    let authority = with_scheme
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or("");
    let has_port = if let Some(end) = authority.rfind(']') {
        authority[end..].contains(':') // IPv6 literal, e.g. [::1]:11434
    } else {
        authority.contains(':')
    };
    if has_port {
        with_scheme
    } else {
        format!("{with_scheme}:11434")
    }
}

#[derive(Debug, Serialize)]
pub struct ChatRequest {
    pub model: String,
    pub stream: bool,
    pub format: String,
    pub options: Options,
    pub messages: Vec<ChatMessage>,
}

#[derive(Debug, Serialize)]
pub struct Options {
    pub temperature: f32,
}

#[derive(Debug, Serialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    #[serde(default)]
    message: Option<ResponseMessage>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ResponseMessage {
    #[serde(default)]
    content: String,
}

/// Extract the assistant text from an `/api/chat` response.
fn response_text(body: &str) -> Result<String, ModelError> {
    let parsed: ChatResponse = serde_json::from_str(body)
        .map_err(|e| ModelError::InvalidResponse(format!("unexpected Ollama response: {e}")))?;
    if let Some(err) = parsed.error {
        return Err(ModelError::Request(err));
    }
    let text = parsed.message.map(|m| m.content).unwrap_or_default();
    if text.trim().is_empty() {
        return Err(ModelError::InvalidResponse(
            "response had no text content".into(),
        ));
    }
    Ok(text)
}

/// Turn an HTTP error into something actionable.
fn http_error(model: &str, status: reqwest::StatusCode, body: &str) -> ModelError {
    let detail = serde_json::from_str::<ChatResponse>(body)
        .ok()
        .and_then(|r| r.error)
        .unwrap_or_else(|| body.to_string());
    if status == reqwest::StatusCode::NOT_FOUND {
        ModelError::Request(format!(
            "Ollama does not have model `{model}` ({detail}); run `ollama pull {model}`"
        ))
    } else {
        ModelError::Request(format!("HTTP {status}: {detail}"))
    }
}

/// Prompt and completion tokens reported in a response, or zeros.
fn response_usage(body: &str) -> (u64, u64) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return (0, 0);
    };
    let u = Some(&v);
    let n = |k: &str| {
        u.and_then(|u| u.get(k))
            .and_then(|x| x.as_u64())
            .unwrap_or(0)
    };
    (n("prompt_eval_count"), n("eval_count"))
}

#[async_trait]
impl ModelProvider for OllamaProvider {
    fn name(&self) -> &str {
        &self.name
    }

    async fn next_decision(&self, ctx: &AgentContext) -> Result<AgentDecision, ModelError> {
        let response = self
            .client
            .post(self.endpoint())
            .json(&self.request_body(ctx))
            .send()
            .await
            .map_err(|e| {
                ModelError::Request(format!(
                    "could not reach Ollama at {} ({e}); is `ollama serve` running?",
                    self.base_url
                ))
            })?;

        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|e| ModelError::Request(e.to_string()))?;
        if !status.is_success() {
            return Err(http_error(&self.model, status, &body));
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
    use crate::Verdict;

    #[test]
    fn reads_token_usage() {
        let body = r#"{"prompt_eval_count":12,"eval_count":3}"#;
        assert_eq!(response_usage(body), (12, 3));
        assert_eq!(response_usage("not json"), (0, 0));
    }

    #[test]
    fn request_body_asks_for_json_without_streaming() {
        let p = OllamaProvider::new("qwen3:8b");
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
        assert_eq!(body["model"], "qwen3:8b");
        assert_eq!(body["stream"], false);
        assert_eq!(body["format"], "json");
        assert_eq!(body["options"]["temperature"], 0.0);
        assert_eq!(body["messages"][0]["role"], "system");
        assert!(body["messages"][1]["content"]
            .as_str()
            .unwrap()
            .contains("Open pricing"));
        assert_eq!(p.name(), "ollama/qwen3:8b");
    }

    #[test]
    fn host_forms_are_normalized() {
        let ep = |h: &str| OllamaProvider::new("m").with_base_url(h).endpoint();
        assert_eq!(
            OllamaProvider::new("m").endpoint(),
            "http://localhost:11434/api/chat"
        );
        assert_eq!(ep("http://gpu-box:8080/"), "http://gpu-box:8080/api/chat");
        assert_eq!(ep("gpu-box:8080"), "http://gpu-box:8080/api/chat");
        assert_eq!(ep("gpu-box"), "http://gpu-box:11434/api/chat");
        assert_eq!(ep("0.0.0.0"), "http://127.0.0.1:11434/api/chat");
        assert_eq!(
            ep("https://ollama.example"),
            "https://ollama.example:11434/api/chat"
        );
        assert_eq!(ep("[::1]"), "http://[::1]:11434/api/chat");
        assert_eq!(ep("[::1]:9000"), "http://[::1]:9000/api/chat");
    }

    #[test]
    fn extracts_message_content() {
        let body = r#"{"model":"qwen3","created_at":"2026-01-01T00:00:00Z","message":{"role":"assistant","content":"{\"decision\":\"finish\",\"verdict\":\"pass\",\"reason\":\"ok\"}"},"done":true}"#;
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
    fn errors_are_reported() {
        assert!(response_text(r#"{"error":"boom"}"#).is_err());
        assert!(response_text(r#"{"message":{"role":"assistant","content":""}}"#).is_err());
        let err = http_error(
            "llama9",
            reqwest::StatusCode::NOT_FOUND,
            r#"{"error":"model 'llama9' not found"}"#,
        )
        .to_string();
        assert!(err.contains("ollama pull llama9"));
    }
}
