//! Model provider abstraction.
//!
//! The agent loop in `testarena-core` asks a [`ModelProvider`] for the next
//! [`AgentDecision`] given an [`AgentContext`]. Concrete providers (Anthropic,
//! OpenAI-compatible, Ollama) live behind this trait so they can be swapped.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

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

/// What the model wants to do next.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum AgentDecision {
    Act { action: Action, reason: String },
    Finish { verdict: Verdict, reason: String },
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
}

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("model provider request failed: {0}")]
    Request(String),
    #[error("model returned an invalid decision: {0}")]
    InvalidResponse(String),
}

/// A source of agent decisions: a hosted model, a local model, or a script.
#[async_trait]
pub trait ModelProvider: Send + Sync {
    /// Human-readable provider name, e.g. `anthropic/claude-sonnet`.
    fn name(&self) -> &str;

    /// Choose the next action (or finish) for the given context.
    async fn next_decision(&self, ctx: &AgentContext) -> Result<AgentDecision, ModelError>;
}

/// A provider that replays a fixed list of decisions. Used in tests and demos.
pub struct ScriptedProvider {
    decisions: std::sync::Mutex<std::collections::VecDeque<AgentDecision>>,
}

impl ScriptedProvider {
    pub fn new(decisions: impl IntoIterator<Item = AgentDecision>) -> Self {
        Self {
            decisions: std::sync::Mutex::new(decisions.into_iter().collect()),
        }
    }
}

#[async_trait]
impl ModelProvider for ScriptedProvider {
    fn name(&self) -> &str {
        "scripted"
    }

    async fn next_decision(&self, _ctx: &AgentContext) -> Result<AgentDecision, ModelError> {
        let mut queue = self
            .decisions
            .lock()
            .map_err(|e| ModelError::Request(e.to_string()))?;
        Ok(queue.pop_front().unwrap_or(AgentDecision::Finish {
            verdict: Verdict::Blocked,
            reason: "script exhausted".into(),
        }))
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
