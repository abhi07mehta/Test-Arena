//! Model provider abstraction.
//!
//! The agent loop in `testarena-core` asks a [`ModelProvider`] for the next
//! [`AgentDecision`] given an [`AgentContext`]. Concrete providers (Anthropic,
//! OpenAI-compatible, Ollama) live behind this trait so they can be swapped.

pub mod anthropic;
pub mod ollama;
pub mod openai;
pub mod prompt;
pub mod scripted;
pub mod usage;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

pub use anthropic::AnthropicProvider;
pub use ollama::OllamaProvider;
pub use openai::OpenAiProvider;
pub use scripted::ScriptFileProvider;
pub use usage::{known_price, Price, Usage, UsageMeter};

/// A single browser action the agent can request. The set is deliberately
/// small and fixed so page content can never make the agent run arbitrary code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// Click the element with this ref from the latest observation.
    Click { element: String },
    /// Type text into an element. `{{SECRET_NAME}}` placeholders are filled by the driver.
    Fill { element: String, value: String },
    /// Press a keyboard key, e.g. `Enter`.
    Press { key: String },
    /// Navigate to a URL inside the plan's allowed origins.
    Navigate { url: String },
    /// Scroll the page by a number of pixels.
    Scroll { dy: i32 },
    /// Wait for a number of milliseconds.
    Wait { ms: u64 },
}

/// Outcome the model reports when it decides a goal is finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Pass,
    Fail,
    Blocked,
}

/// How bad a reported bug is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Low,
    #[default]
    Medium,
    High,
}

/// What the model wants to do next.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum AgentDecision {
    Act {
        action: Action,
        reason: String,
    },
    /// Record a bug and keep testing.
    Report {
        bug: String,
        #[serde(default)]
        severity: Severity,
    },
    Finish {
        verdict: Verdict,
        reason: String,
    },
}

/// Everything the model needs to choose the next step.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentContext {
    /// The plain-English goal being tested.
    pub goal: String,
    /// Current page URL.
    pub url: String,
    /// Compact accessibility snapshot of the page (untrusted page content).
    pub snapshot: String,
    /// Short descriptions of previous steps, oldest first.
    pub history: Vec<String>,
    /// Exploration mode: no single task, find and report bugs.
    #[serde(default)]
    pub explore: bool,
    /// The kind of user to play, from the plan (trusted): how this user
    /// behaves, in plain English. `None` for a neutral tester.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persona: Option<String>,
    /// Errors the page reported since the last step (console errors, uncaught
    /// exceptions, failed or 4xx/5xx requests). Untrusted page content.
    #[serde(default)]
    pub events: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("model provider request failed: {0}")]
    Request(String),
    #[error("model returned an invalid decision: {0}")]
    InvalidResponse(String),
    #[error("model configuration error: {0}")]
    Config(String),
}

/// Build a provider from a plan's `model` field, e.g. `anthropic/claude-sonnet-5-5`
/// or `openai/gpt-5`. Everything after the first `/` is the model name, so
/// names that contain slashes (common on OpenRouter) work.
///
/// `env` looks up environment variables (pass `|k| std::env::var(k).ok()`); it is
/// a parameter so this can be tested without touching the real environment.
pub fn provider_from_spec(
    spec: &str,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Box<dyn ModelProvider>, ModelError> {
    let (provider, model) = spec.split_once('/').ok_or_else(|| {
        ModelError::Config(format!(
            "model `{spec}` must look like `provider/model`, e.g. `anthropic/claude-sonnet-5-5`"
        ))
    })?;
    if model.is_empty() {
        return Err(ModelError::Config(format!(
            "model `{spec}` has no model name"
        )));
    }
    match provider {
        "anthropic" => {
            let key = env("ANTHROPIC_API_KEY")
                .filter(|k| !k.is_empty())
                .ok_or_else(|| {
                    ModelError::Config("set ANTHROPIC_API_KEY to use Anthropic models".into())
                })?;
            let mut p = AnthropicProvider::new(key, model);
            if let Some(url) = env("ANTHROPIC_BASE_URL").filter(|u| !u.is_empty()) {
                p = p.with_base_url(url);
            }
            Ok(Box::new(p))
        }
        "openai" => {
            // A custom base URL usually means a local or self-hosted server,
            // which often needs no key; api.openai.com always does.
            let base_url = env("OPENAI_BASE_URL").filter(|u| !u.is_empty());
            let key = env("OPENAI_API_KEY").filter(|k| !k.is_empty());
            if key.is_none() && base_url.is_none() {
                return Err(ModelError::Config(
                    "set OPENAI_API_KEY to use OpenAI models, or OPENAI_BASE_URL for another OpenAI-compatible server".into(),
                ));
            }
            let mut p = OpenAiProvider::new(key, model);
            if let Some(url) = base_url {
                p = p.with_base_url(url);
            }
            Ok(Box::new(p))
        }
        "ollama" => {
            let mut p = OllamaProvider::new(model);
            if let Some(host) = env("OLLAMA_HOST").filter(|h| !h.is_empty()) {
                p = p.with_base_url(host);
            }
            Ok(Box::new(p))
        }
        "scripted" => Ok(Box::new(ScriptFileProvider::load(std::path::Path::new(
            model,
        ))?)),
        other => Err(ModelError::Config(format!(
            "unknown model provider `{other}` (supported: anthropic, openai, ollama, scripted)"
        ))),
    }
}

/// Make file paths inside a model spec relative to `base` (the plan's
/// folder): `scripted/e2e.script.json` next to the plan works from any
/// working directory. Other specs are returned unchanged.
pub fn resolve_spec_paths(spec: &str, base: &std::path::Path) -> String {
    match spec.split_once('/') {
        Some(("scripted", path)) if std::path::Path::new(path).is_relative() => {
            format!("scripted/{}", base.join(path).display())
        }
        _ => spec.to_string(),
    }
}

/// Settings and keys the model providers read. They belong to the person
/// running Test-Arena, so plans cannot ask for them as secrets: a plan could
/// otherwise have the agent type the user's API key into the site under test.
pub const PROVIDER_SETTINGS: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_BASE_URL",
    "OPENAI_API_KEY",
    "OPENAI_BASE_URL",
    "OLLAMA_HOST",
];

/// A source of agent decisions: a hosted model, a local model, or a script.
#[async_trait]
pub trait ModelProvider: Send + Sync {
    /// Human-readable provider name, e.g. `anthropic/claude-sonnet`.
    fn name(&self) -> &str;

    /// Choose the next action (or finish) for the given context.
    async fn next_decision(&self, ctx: &AgentContext) -> Result<AgentDecision, ModelError>;

    /// Tokens spent so far by this provider (all browsers of a run share it).
    fn usage(&self) -> Usage {
        Usage::default()
    }
}

/// A provider that replays a fixed list of decisions. Used in tests and demos.
pub struct ScriptedProvider {
    decisions: std::sync::Mutex<std::collections::VecDeque<AgentDecision>>,
    tokens_per_call: (u64, u64),
    meter: UsageMeter,
}

impl ScriptedProvider {
    pub fn new(decisions: impl IntoIterator<Item = AgentDecision>) -> Self {
        Self {
            decisions: std::sync::Mutex::new(decisions.into_iter().collect()),
            tokens_per_call: (0, 0),
            meter: UsageMeter::default(),
        }
    }

    /// Pretend every call used this many input and output tokens.
    pub fn with_tokens_per_call(mut self, input: u64, output: u64) -> Self {
        self.tokens_per_call = (input, output);
        self
    }
}

#[async_trait]
impl ModelProvider for ScriptedProvider {
    fn name(&self) -> &str {
        "scripted"
    }

    async fn next_decision(&self, _ctx: &AgentContext) -> Result<AgentDecision, ModelError> {
        self.meter
            .record(self.tokens_per_call.0, self.tokens_per_call.1);
        let mut queue = self
            .decisions
            .lock()
            .map_err(|e| ModelError::Request(e.to_string()))?;
        Ok(queue.pop_front().unwrap_or(AgentDecision::Finish {
            verdict: Verdict::Blocked,
            reason: "script exhausted".into(),
        }))
    }

    fn usage(&self) -> Usage {
        self.meter.total()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decision_round_trips_as_json() {
        let d = AgentDecision::Act {
            action: Action::Click {
                element: "e42".into(),
            },
            reason: "open sign-up".into(),
        };
        let json = serde_json::to_string(&d).unwrap();
        assert!(json.contains("\"decision\":\"act\""));
        let back: AgentDecision = serde_json::from_str(&json).unwrap();
        assert_eq!(back, d);
    }

    #[test]
    fn builds_anthropic_provider_from_spec() {
        let env = |k: &str| (k == "ANTHROPIC_API_KEY").then(|| "test-key".to_string());
        let p = provider_from_spec("anthropic/claude-test", env).unwrap();
        assert_eq!(p.name(), "anthropic/claude-test");
    }

    #[test]
    fn builds_openai_provider_from_spec() {
        let env = |k: &str| (k == "OPENAI_API_KEY").then(|| "test-key".to_string());
        let p = provider_from_spec("openai/gpt-test", env).unwrap();
        assert_eq!(p.name(), "openai/gpt-test");
    }

    #[test]
    fn openai_compatible_server_needs_no_key() {
        let env =
            |k: &str| (k == "OPENAI_BASE_URL").then(|| "http://localhost:1234/v1".to_string());
        let p = provider_from_spec("openai/meta-llama/llama-4", env).unwrap();
        assert_eq!(p.name(), "openai/meta-llama/llama-4");
    }

    #[test]
    fn builds_ollama_provider_without_any_env() {
        let p = provider_from_spec("ollama/qwen3:8b", |_| None).unwrap();
        assert_eq!(p.name(), "ollama/qwen3:8b");
    }

    #[test]
    fn script_paths_resolve_against_the_plan_folder() {
        let base = std::path::Path::new("plans");
        assert_eq!(
            resolve_spec_paths("scripted/run.json", base),
            format!("scripted/{}", base.join("run.json").display())
        );
        let abs = std::env::temp_dir().join("run.json");
        let spec = format!("scripted/{}", abs.display());
        assert_eq!(resolve_spec_paths(&spec, base), spec);
        assert_eq!(
            resolve_spec_paths("anthropic/claude-x", base),
            "anthropic/claude-x"
        );
    }

    #[test]
    fn spec_errors_are_helpful() {
        let no_env = |_: &str| None;
        let err = |spec| provider_from_spec(spec, no_env).err().unwrap().to_string();
        assert!(err("claude").contains("provider/model"));
        assert!(err("anthropic/").contains("no model name"));
        assert!(err("anthropic/claude-test").contains("ANTHROPIC_API_KEY"));
        assert!(err("openai/gpt-test").contains("OPENAI_API_KEY"));
        assert!(err("acme/model").contains("unknown model provider"));
    }

    #[tokio::test]
    async fn scripted_provider_blocks_when_exhausted() {
        let p = ScriptedProvider::new([]);
        let d = p.next_decision(&AgentContext::default()).await.unwrap();
        assert!(matches!(
            d,
            AgentDecision::Finish {
                verdict: Verdict::Blocked,
                ..
            }
        ));
    }
}
