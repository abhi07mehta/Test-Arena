//! Test plan files (YAML) that live in the user's repository.

use serde::{Deserialize, Serialize};
use std::path::Path;
use testarena_driver::Engine;

/// A test plan: where to test, in which browsers, and what to achieve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub name: String,
    pub base_url: String,
    #[serde(default = "default_browsers")]
    pub browsers: Vec<Engine>,
    /// Model to use, as `provider/model`, e.g. `anthropic/claude-sonnet` or `ollama/qwen3`.
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub budget: Budget,
    /// Names of secrets to load from the OS keychain. Values never appear in the plan.
    #[serde(default)]
    pub secrets: Vec<String>,
    /// Plain-English goals, tested in order.
    pub goals: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Budget {
    #[serde(default = "default_max_steps")]
    pub max_steps: u32,
    #[serde(default)]
    pub max_cost_usd: Option<f64>,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            max_steps: default_max_steps(),
            max_cost_usd: None,
        }
    }
}

fn default_browsers() -> Vec<Engine> {
    vec![Engine::Chromium]
}

fn default_max_steps() -> u32 {
    40
}

#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    #[error("could not read plan file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid plan YAML: {0}")]
    Yaml(#[from] serde_yaml::Error),
    #[error("invalid plan: {0}")]
    Invalid(String),
}

impl Plan {
    pub fn from_yaml(text: &str) -> Result<Self, PlanError> {
        let plan: Plan = serde_yaml::from_str(text)?;
        plan.validate()?;
        Ok(plan)
    }

    pub fn load(path: &Path) -> Result<Self, PlanError> {
        Self::from_yaml(&std::fs::read_to_string(path)?)
    }

    fn validate(&self) -> Result<(), PlanError> {
        if self.goals.is_empty() {
            return Err(PlanError::Invalid("a plan needs at least one goal".into()));
        }
        if self.browsers.is_empty() {
            return Err(PlanError::Invalid(
                "a plan needs at least one browser".into(),
            ));
        }
        if !(self.base_url.starts_with("http://") || self.base_url.starts_with("https://")) {
            return Err(PlanError::Invalid(format!(
                "base_url must start with http:// or https://, got `{}`",
                self.base_url
            )));
        }
        if let Some(bad) = self
            .secrets
            .iter()
            .find(|n| !crate::secrets::is_valid_name(n))
        {
            return Err(PlanError::Invalid(format!(
                "secret name `{bad}` must use only letters, digits and _, and not start with a digit"
            )));
        }
        if self.budget.max_steps == 0 {
            return Err(PlanError::Invalid(
                "budget.max_steps must be at least 1".into(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r#"
name: Checkout
base_url: http://localhost:3000
browsers: [chromium, firefox]
budget: { max_steps: 25 }
goals:
  - Log in with the test account
  - Complete checkout
"#;

    #[test]
    fn parses_example_plan() {
        let plan = Plan::from_yaml(EXAMPLE).unwrap();
        assert_eq!(plan.browsers, vec![Engine::Chromium, Engine::Firefox]);
        assert_eq!(plan.budget.max_steps, 25);
        assert_eq!(plan.goals.len(), 2);
    }

    #[test]
    fn defaults_to_chromium() {
        let plan =
            Plan::from_yaml("name: x\nbase_url: https://example.com\ngoals: [Open home]").unwrap();
        assert_eq!(plan.browsers, vec![Engine::Chromium]);
        assert_eq!(plan.budget.max_steps, 40);
    }

    #[test]
    fn rejects_plan_without_goals() {
        let err = Plan::from_yaml("name: x\nbase_url: https://example.com\ngoals: []").unwrap_err();
        assert!(matches!(err, PlanError::Invalid(_)));
    }

    #[test]
    fn rejects_bad_secret_names() {
        let err = Plan::from_yaml("name: x\nbase_url: http://x/\nsecrets: [my-pass]\ngoals: [a]")
            .unwrap_err();
        assert!(err.to_string().contains("my-pass"));
    }

    #[test]
    fn rejects_non_http_url() {
        let err = Plan::from_yaml("name: x\nbase_url: file:///etc\ngoals: [a]").unwrap_err();
        assert!(matches!(err, PlanError::Invalid(_)));
    }
}
