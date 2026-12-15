//! The observe → decide → act → verify loop for one goal in one browser.

use crate::secrets::Secrets;
use serde::Serialize;
use testarena_ai::{AgentContext, AgentDecision, ModelProvider, Verdict};
use testarena_driver::{ActionOutcome, BrowserDriver, DriverError, PageEvent, SessionId};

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

impl GoalResult {
    /// A goal that never started, e.g. because the step budget ran out.
    pub fn not_run(goal: &str, verdict: Verdict, reason: &str) -> Self {
        Self {
            goal: goal.to_string(),
            verdict,
            reason: reason.to_string(),
            steps: Vec::new(),
        }
    }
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
    secrets: &Secrets,
) -> Result<GoalResult, AgentError> {
    let mut steps = Vec::new();
    let mut history = Vec::new();

    for index in 0..max_steps {
        // Observe. Secret values are masked before anything else sees them.
        let mut obs = driver.observe(session).await?;
        obs.url = secrets.mask(&obs.url);
        obs.title = secrets.mask(&obs.title);
        obs.snapshot = secrets.mask(&obs.snapshot);
        for event in &mut obs.events {
            event.message = secrets.mask(&event.message);
        }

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
                // Act: fill `{{NAME}}` placeholders only at the last moment.
                let outcome = match secrets.fill_action(action) {
                    Ok(filled) => {
                        let mut outcome = driver.act(session, &filled).await?;
                        outcome.error = outcome.error.map(|e| secrets.mask(&e));
                        outcome
                    }
                    Err(e) => ActionOutcome {
                        ok: false,
                        error: Some(e),
                    },
                };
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
pub(crate) mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::sync::Mutex;
    use testarena_ai::{Action, ScriptedProvider};
    use testarena_driver::{LaunchOptions, Observation};

    /// A fake browser that records what it is asked to do.
    #[derive(Default)]
    pub(crate) struct FakeDriver {
        pub actions: Mutex<Vec<Action>>,
        pub visited: Mutex<Vec<String>>,
        pub launches: Mutex<u32>,
        pub closes: Mutex<u32>,
        pub fail_launch: bool,
        pub launch_barrier: Option<tokio::sync::Barrier>,
        /// Text the page shows; defaults to one "Sign up" button.
        pub page_text: Mutex<Option<String>>,
    }

    #[async_trait]
    impl BrowserDriver for FakeDriver {
        async fn launch(&self, _: LaunchOptions) -> Result<SessionId, DriverError> {
            if let Some(barrier) = &self.launch_barrier {
                tokio::time::timeout(std::time::Duration::from_secs(5), barrier.wait())
                    .await
                    .map_err(|_| DriverError::Remote("launches did not overlap".into()))?;
            }
            if self.fail_launch {
                return Err(DriverError::Remote("browser not installed".into()));
            }
            *self.launches.lock().unwrap() += 1;
            Ok(SessionId("fake-1".into()))
        }
        async fn goto(&self, _: &SessionId, url: &str) -> Result<(), DriverError> {
            self.visited.lock().unwrap().push(url.to_string());
            Ok(())
        }
        async fn observe(&self, _: &SessionId) -> Result<Observation, DriverError> {
            let snapshot = self
                .page_text
                .lock()
                .unwrap()
                .clone()
                .unwrap_or_else(|| "- button \"Sign up\" [ref=e1]".into());
            Ok(Observation {
                url: "http://localhost/".into(),
                title: "Home".into(),
                snapshot,
                ..Default::default()
            })
        }
        async fn act(&self, _: &SessionId, action: &Action) -> Result<ActionOutcome, DriverError> {
            self.actions.lock().unwrap().push(action.clone());
            // Like a real page, show what was typed.
            if let Action::Fill { value, .. } = action {
                *self.page_text.lock().unwrap() =
                    Some(format!("- textbox \"Password\" [ref=e1]: {value}"));
            }
            Ok(ActionOutcome {
                ok: true,
                error: None,
            })
        }
        async fn close(&self, _: &SessionId) -> Result<(), DriverError> {
            *self.closes.lock().unwrap() += 1;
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
        let result = run_goal(
            &driver,
            &model,
            &session,
            "Open sign-up",
            10,
            &Secrets::default(),
        )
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
        let result = run_goal(
            &driver,
            &model,
            &session,
            "Never ends",
            3,
            &Secrets::default(),
        )
        .await
        .unwrap();

        assert_eq!(result.verdict, Verdict::Blocked);
        assert_eq!(result.steps.len(), 3);
    }

    /// Records what the model is shown.
    struct RecordingProvider {
        inner: ScriptedProvider,
        seen: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl ModelProvider for RecordingProvider {
        fn name(&self) -> &str {
            "recording"
        }
        async fn next_decision(
            &self,
            ctx: &AgentContext,
        ) -> Result<AgentDecision, testarena_ai::ModelError> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("{}\n{}", ctx.snapshot, ctx.history.join("\n")));
            self.inner.next_decision(ctx).await
        }
    }

    #[tokio::test]
    async fn secrets_reach_the_page_but_never_the_model() {
        let driver = FakeDriver::default();
        let fill = |value: &str| AgentDecision::Act {
            action: Action::Fill {
                element: "e1".into(),
                value: value.into(),
            },
            reason: "type password".into(),
        };
        let model = RecordingProvider {
            inner: ScriptedProvider::new([
                fill("{{PASSWORD}}"),
                fill("{{INVENTED}}"),
                AgentDecision::Finish {
                    verdict: Verdict::Pass,
                    reason: "done".into(),
                },
            ]),
            seen: Mutex::default(),
        };
        let secrets = Secrets::new([("PASSWORD".to_string(), "hunter22".to_string())]);
        let session = SessionId("fake-1".into());
        let result = run_goal(&driver, &model, &session, "Log in", 10, &secrets)
            .await
            .unwrap();

        // The page got the real value, once; the invented secret never reached it.
        let actions = driver.actions.lock().unwrap();
        assert_eq!(actions.len(), 1);
        assert_eq!(
            actions[0],
            Action::Fill {
                element: "e1".into(),
                value: "hunter22".into()
            }
        );
        // The model saw the placeholder where the page showed the value.
        let seen = model.seen.lock().unwrap();
        assert!(seen.iter().all(|s| !s.contains("hunter22")), "{seen:?}");
        assert!(seen[1].contains(": {{PASSWORD}}"), "{seen:?}");
        // The invented placeholder failed as a step instead of reaching the page.
        assert!(!result.steps[1].ok);
        assert!(result.steps[1]
            .error
            .as_deref()
            .unwrap()
            .contains("unknown secret {{INVENTED}}"));
        let record = serde_json::to_string(&result).unwrap();
        assert!(!record.contains("hunter22"));
    }
}
