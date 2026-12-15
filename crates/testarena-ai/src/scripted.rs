//! A provider that plays decisions from a JSON file: `model: scripted/<path>`,
//! with relative paths resolved against the plan file's folder.
//!
//! Used for demos and CI, where the pipeline (browser, agent loop, findings,
//! reports) must be tested without a model or an API key.
//!
//! ```json
//! { "goals": { "Search for mugs": [ {"decision":"act", ...}, {"decision":"finish", ...} ] } }
//! ```
//!
//! The script is keyed by goal text. A goal's position in its script is the
//! number of steps already in its history, so the same script can drive
//! several browsers in parallel. Elements may be refs or Playwright selectors
//! (`role=button[name="Go"]`), since refs are not known in advance.

use crate::{AgentContext, AgentDecision, ModelError, ModelProvider, Usage, UsageMeter, Verdict};
use async_trait::async_trait;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Deserialize)]
pub struct Script {
    pub goals: HashMap<String, Vec<AgentDecision>>,
}

pub struct ScriptFileProvider {
    name: String,
    script: Script,
    /// Counts calls; scripts use no tokens.
    meter: UsageMeter,
}

impl ScriptFileProvider {
    pub fn load(path: &Path) -> Result<Self, ModelError> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            ModelError::Config(format!("cannot read script {}: {e}", path.display()))
        })?;
        Self::from_json(&format!("scripted/{}", path.display()), &text)
    }

    pub fn from_json(name: &str, json: &str) -> Result<Self, ModelError> {
        let script = serde_json::from_str(json)
            .map_err(|e| ModelError::Config(format!("invalid script {name}: {e}")))?;
        Ok(Self {
            name: name.to_string(),
            script,
            meter: UsageMeter::default(),
        })
    }
}

/// Steps taken so far: history lines that start with the step number
/// (`3: Click …`), not notes.
fn steps_taken(ctx: &AgentContext) -> usize {
    ctx.history
        .iter()
        .filter(|h| {
            h.split_once(':')
                .is_some_and(|(n, _)| n.parse::<u32>().is_ok())
        })
        .count()
}

#[async_trait]
impl ModelProvider for ScriptFileProvider {
    fn name(&self) -> &str {
        &self.name
    }

    async fn next_decision(&self, ctx: &AgentContext) -> Result<AgentDecision, ModelError> {
        self.meter.record(0, 0);
        let Some(steps) = self.script.goals.get(&ctx.goal) else {
            return Ok(AgentDecision::Finish {
                verdict: Verdict::Blocked,
                reason: format!("the script has no steps for goal \"{}\"", ctx.goal),
            });
        };
        Ok(steps
            .get(steps_taken(ctx))
            .cloned()
            .unwrap_or(AgentDecision::Finish {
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
    use crate::Action;

    const SCRIPT: &str = r#"{"goals":{"Search":[
        {"decision":"act","action":{"type":"fill","element":"input[name=q]","value":"mug"},"reason":"type"},
        {"decision":"report","bug":"case-sensitive"},
        {"decision":"finish","verdict":"fail","reason":"no results"}
    ]}}"#;

    fn ctx(goal: &str, history: &[&str]) -> AgentContext {
        AgentContext {
            goal: goal.into(),
            history: history.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn plays_each_goal_by_its_own_progress() {
        let p = ScriptFileProvider::from_json("scripted/test", SCRIPT).unwrap();
        let first = p.next_decision(&ctx("Search", &[])).await.unwrap();
        assert!(matches!(
            first,
            AgentDecision::Act {
                action: Action::Fill { .. },
                ..
            }
        ));
        // Notes do not count as steps.
        let second = p
            .next_decision(&ctx("Search", &["note: blocked", "0: Fill … -> ok"]))
            .await
            .unwrap();
        assert!(matches!(second, AgentDecision::Report { .. }));
        let third = p
            .next_decision(&ctx("Search", &["0: Fill", "1: reported bug"]))
            .await
            .unwrap();
        assert!(matches!(
            third,
            AgentDecision::Finish {
                verdict: Verdict::Fail,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn unknown_goals_and_exhausted_scripts_block() {
        let p = ScriptFileProvider::from_json("scripted/test", SCRIPT).unwrap();
        for c in [ctx("Other", &[]), ctx("Search", &["0: a", "1: b", "2: c"])] {
            assert!(matches!(
                p.next_decision(&c).await.unwrap(),
                AgentDecision::Finish {
                    verdict: Verdict::Blocked,
                    ..
                }
            ));
        }
    }

    #[test]
    fn bad_scripts_are_config_errors() {
        assert!(matches!(
            ScriptFileProvider::from_json("x", "{}"),
            Err(ModelError::Config(_))
        ));
    }
}
