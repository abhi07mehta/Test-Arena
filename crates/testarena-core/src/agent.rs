//! The observe → decide → act → verify loop for one goal in one browser.

use serde::Serialize;
use testarena_ai::{AgentContext, AgentDecision, ModelProvider, Verdict};
use testarena_driver::{BrowserDriver, DriverError, PageEvent, SessionId};

/// One completed step of the loop.
#[derive(Debug, Clone, Serialize)]
pub struct StepRecord {
    pub index: u32,
    pub url: String,
    pub decision: AgentDecision,
    pub ok: bool,
    pub error: Option<String>,
    pub events: Vec<PageEvent>,
}

/// Result of testing one goal in one browser session.
#[derive(Debug, Clone, Serialize)]
pub struct GoalResult {
    pub goal: String,
    pub verdict: Verdict,
    pub reason: String,
    pub steps: Vec<StepRecord>,
}

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error(transparent)]
    Driver(#[from] DriverError),
    #[error(transparent)]
    Model(#[from] testarena_ai::ModelError),
}

/// Run the agent loop for `goal` until the model finishes or `max_steps` is reached.
pub async fn run_goal(
    driver: &dyn BrowserDriver,
    model: &dyn ModelProvider,
    session: &SessionId,
    goal: &str,
    max_steps: u32,
) -> Result<GoalResult, AgentError> {
    let mut steps = Vec::new();
    let mut history = Vec::new();

    for index in 0..max_steps {
        // Observe
        let obs = driver.observe(session).await?;

        // Decide
        let ctx = AgentContext {
            goal: goal.to_string(),
            url: obs.url.clone(),
            snapshot: obs.snapshot.clone(),
            history: history.clone(),
        };
        let decision = model.next_decision(&ctx).await?;

        match &decision {
            AgentDecision::Finish { verdict, reason } => {
                tracing::info!(goal, ?verdict, "goal finished");
                steps.push(StepRecord {
                    index,
                    url: obs.url,
                    decision: decision.clone(),
                    ok: true,
                    error: None,
                    events: obs.events,
                });
                return Ok(GoalResult {
                    goal: goal.to_string(),
                    verdict: *verdict,
                    reason: reason.clone(),
                    steps,
                });
            }
            AgentDecision::Act { action, reason } => {
                // Act
                let outcome = driver.act(session, action).await?;
                // Verify: record the outcome and anything the page reported.
                history.push(format!(
                    "{index}: {action:?} ({reason}) -> {}",
                    if outcome.ok { "ok" } else { "failed" }
                ));
                steps.push(StepRecord {
                    index,
                    url: obs.url,
                    decision: decision.clone(),
                    ok: outcome.ok,
                    error: outcome.error,
                    events: obs.events,
                });
            }
        }
    }

    Ok(GoalResult {
        goal: goal.to_string(),
        verdict: Verdict::Blocked,
        reason: format!("step budget of {max_steps} spent before the goal finished"),
        steps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::sync::Mutex;
    use testarena_ai::{Action, ScriptedProvider};
    use testarena_driver::{ActionOutcome, LaunchOptions, Observation};

    /// A fake browser that records actions instead of performing them.
    #[derive(Default)]
    struct FakeDriver {
        actions: Mutex<Vec<Action>>,
    }

    #[async_trait]
    impl BrowserDriver for FakeDriver {
        async fn launch(&self, _: LaunchOptions) -> Result<SessionId, DriverError> {
            Ok(SessionId("fake-1".into()))
        }
        async fn goto(&self, _: &SessionId, _: &str) -> Result<(), DriverError> {
            Ok(())
        }
        async fn observe(&self, _: &SessionId) -> Result<Observation, DriverError> {
            Ok(Observation {
                url: "http://localhost/".into(),
                title: "Home".into(),
                snapshot: "- button \"Sign up\" [ref=e1]".into(),
                ..Default::default()
            })
        }
        async fn act(&self, _: &SessionId, action: &Action) -> Result<ActionOutcome, DriverError> {
            self.actions.lock().unwrap().push(action.clone());
            Ok(ActionOutcome {
                ok: true,
                error: None,
            })
        }
        async fn close(&self, _: &SessionId) -> Result<(), DriverError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn runs_until_model_finishes() {
        let driver = FakeDriver::default();
        let model = ScriptedProvider::new([
            AgentDecision::Act {
                action: Action::Click {
                    element: "e1".into(),
                },
                reason: "open sign-up".into(),
            },
            AgentDecision::Finish {
                verdict: Verdict::Pass,
                reason: "sign-up form shown".into(),
            },
        ]);
        let session = SessionId("fake-1".into());
        let result = run_goal(&driver, &model, &session, "Open sign-up", 10)
            .await
            .unwrap();

        assert_eq!(result.verdict, Verdict::Pass);
        assert_eq!(result.steps.len(), 2);
        assert_eq!(driver.actions.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn stops_at_step_budget() {
        let driver = FakeDriver::default();
        let clicks = (0..5).map(|_| AgentDecision::Act {
            action: Action::Wait { ms: 1 },
            reason: "waiting".into(),
        });
        let model = ScriptedProvider::new(clicks);
        let session = SessionId("fake-1".into());
        let result = run_goal(&driver, &model, &session, "Never ends", 3)
            .await
            .unwrap();

        assert_eq!(result.verdict, Verdict::Blocked);
        assert_eq!(result.steps.len(), 3);
    }
}
