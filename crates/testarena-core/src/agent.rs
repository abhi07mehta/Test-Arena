//! The observe → decide → act → verify loop for one goal in one browser.

use crate::scope::Scope;
use crate::secrets::Secrets;
use serde::Serialize;
use std::path::Path;
use testarena_ai::{Action, AgentContext, AgentDecision, ModelProvider, Verdict};
use testarena_driver::{ActionOutcome, BrowserDriver, DriverError, PageEvent, SessionId};

/// One completed step of the loop.
#[derive(Debug, Clone, Serialize)]
pub struct StepRecord {
    pub index: u32,
    pub url: String,
    pub title: String,
    /// Screenshot taken before deciding, relative to the run folder
    /// (e.g. `chromium/g01-s03.png`).
    pub screenshot: Option<String>,
    pub decision: AgentDecision,
    pub ok: bool,
    pub error: Option<String>,
    pub events: Vec<PageEvent>,
}

/// Something worth a tester's attention that the run itself detected, apart
/// from the model's verdict.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    pub kind: FindingKind,
    /// Index of the step during which it was detected.
    pub step: u32,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingKind {
    /// The page or the agent tried to leave the plan's allowed origins.
    BlockedNavigation,
}

/// Result of testing one goal in one browser session.
#[derive(Debug, Clone, Serialize)]
pub struct GoalResult {
    pub goal: String,
    pub verdict: Verdict,
    pub reason: String,
    pub steps: Vec<StepRecord>,
    pub findings: Vec<Finding>,
}

impl GoalResult {
    /// A goal that never started, e.g. because the step budget ran out.
    pub fn not_run(goal: &str, verdict: Verdict, reason: &str) -> Self {
        Self {
            goal: goal.to_string(),
            verdict,
            reason: reason.to_string(),
            steps: Vec::new(),
            findings: Vec::new(),
        }
    }
}

/// What a goal runs with besides the browser and the model.
#[derive(Debug, Clone, Copy)]
pub struct GoalEnv<'a> {
    /// Steps this goal may take.
    pub max_steps: u32,
    pub secrets: &'a Secrets,
    pub scope: &'a Scope,
    /// Folder for this browser's screenshots; `None` takes none.
    pub evidence_dir: Option<&'a Path>,
    /// Position of the goal in the plan, for file names.
    pub goal_index: usize,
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
    env: GoalEnv<'_>,
) -> Result<GoalResult, AgentError> {
    let GoalEnv {
        max_steps,
        secrets,
        scope,
        evidence_dir,
        goal_index,
    } = env;
    let mut steps = Vec::new();
    let mut history = Vec::new();
    let mut findings = Vec::new();

    for index in 0..max_steps {
        // Observe. Secret values are masked before anything else sees them.
        let shot = evidence_dir.map(|dir| {
            let file = format!("g{:02}-s{:02}.png", goal_index + 1, index + 1);
            (dir.join(&file), file)
        });
        let mut obs = driver
            .observe(session, shot.as_ref().map(|(path, _)| path.as_path()))
            .await?;
        // Store the path relative to the run folder: `<engine dir>/<file>`.
        let screenshot = match (&obs.screenshot, &shot, evidence_dir) {
            (Some(_), Some((_, file)), Some(dir)) => Some(match dir.file_name() {
                Some(d) => format!("{}/{file}", d.to_string_lossy()),
                None => file.clone(),
            }),
            _ => None,
        };
        obs.url = secrets.mask(&obs.url);
        obs.title = secrets.mask(&obs.title);
        obs.snapshot = secrets.mask(&obs.snapshot);
        for event in &mut obs.events {
            event.message = secrets.mask(&event.message);
            if event.kind == "blocked" {
                history.push(format!(
                    "note: the page tried to go to {} and was stopped (outside the sites under test)",
                    event.message
                ));
                findings.push(Finding {
                    kind: FindingKind::BlockedNavigation,
                    step: index,
                    message: format!("navigation to {} blocked", event.message),
                });
            }
        }

        // Decide
        let ctx = AgentContext {
            goal: goal.to_string(),
            url: obs.url.clone(),
            snapshot: obs.snapshot.clone(),
            history: history.clone(),
            events: obs
                .events
                .iter()
                .filter(|e| e.kind != "blocked") // already noted in the history
                .map(|e| format!("{}: {}", e.kind, e.message))
                .collect(),
        };
        let decision = model.next_decision(&ctx).await?;

        match &decision {
            AgentDecision::Finish { verdict, reason } => {
                tracing::info!(goal, ?verdict, "goal finished");
                steps.push(StepRecord {
                    index,
                    url: obs.url,
                    title: obs.title,
                    screenshot,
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
                    findings,
                });
            }
            AgentDecision::Act { action, reason } => {
                // Act: check the scope, then fill `{{NAME}}` placeholders
                // only at the last moment.
                let checked = match action {
                    Action::Navigate { url } => scope
                        .check_navigation(&obs.url, url)
                        .map(|url| Action::Navigate { url })
                        .inspect_err(|e| {
                            findings.push(Finding {
                                kind: FindingKind::BlockedNavigation,
                                step: index,
                                message: e.clone(),
                            })
                        }),
                    other => Ok(other.clone()),
                };
                let outcome = match checked.and_then(|a| secrets.fill_action(&a)) {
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
                history.push(match &outcome.error {
                    None if outcome.ok => format!("{index}: {action:?} ({reason}) -> ok"),
                    error => format!(
                        "{index}: {action:?} ({reason}) -> failed: {}",
                        error.as_deref().unwrap_or("unknown error")
                    ),
                });
                steps.push(StepRecord {
                    index,
                    url: obs.url,
                    title: obs.title,
                    screenshot,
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
        findings,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::sync::Mutex;
    use testarena_ai::ScriptedProvider;
    use testarena_driver::{LaunchOptions, Observation};

    pub(crate) fn env<'a>(max_steps: u32, secrets: &'a Secrets, scope: &'a Scope) -> GoalEnv<'a> {
        GoalEnv {
            max_steps,
            secrets,
            scope,
            evidence_dir: None,
            goal_index: 0,
        }
    }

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
        /// Events the next observation reports.
        pub pending_events: Mutex<Vec<PageEvent>>,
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
        async fn observe(
            &self,
            _: &SessionId,
            screenshot: Option<&Path>,
        ) -> Result<Observation, DriverError> {
            if let Some(path) = screenshot {
                std::fs::write(path, b"png").unwrap();
            }
            let snapshot = self
                .page_text
                .lock()
                .unwrap()
                .clone()
                .unwrap_or_else(|| "- button \"Sign up\" [ref=e1]".into());
            let events = std::mem::take(&mut *self.pending_events.lock().unwrap());
            Ok(Observation {
                url: "http://localhost/".into(),
                title: "Home".into(),
                snapshot,
                events,
                screenshot: screenshot.map(|p| p.to_string_lossy().into_owned()),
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
            env(10, &Secrets::default(), &Scope::default()),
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
            env(3, &Secrets::default(), &Scope::default()),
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
        let result = run_goal(
            &driver,
            &model,
            &session,
            "Log in",
            env(10, &secrets, &Scope::default()),
        )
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

    #[tokio::test]
    async fn navigation_outside_scope_is_refused_and_reported() {
        let driver = FakeDriver::default();
        driver.pending_events.lock().unwrap().push(PageEvent {
            kind: "blocked".into(),
            message: "https://ads.example/".into(),
        });
        let navigate = |url: &str| AgentDecision::Act {
            action: Action::Navigate { url: url.into() },
            reason: "go".into(),
        };
        let model = RecordingProvider {
            inner: ScriptedProvider::new([
                navigate("https://evil.example/"),
                navigate("/pricing"),
                AgentDecision::Finish {
                    verdict: Verdict::Pass,
                    reason: "done".into(),
                },
            ]),
            seen: Mutex::default(),
        };
        let scope = Scope::new(["http://localhost/".to_string()]);
        let session = SessionId("fake-1".into());
        let result = run_goal(
            &driver,
            &model,
            &session,
            "Browse",
            env(10, &Secrets::default(), &scope),
        )
        .await
        .unwrap();

        // Only the in-scope, resolved navigation reached the browser.
        assert_eq!(
            driver.actions.lock().unwrap().as_slice(),
            [Action::Navigate {
                url: "http://localhost/pricing".into()
            }]
        );
        assert!(!result.steps[0].ok);
        let kinds: Vec<_> = result.findings.iter().map(|f| (f.kind, f.step)).collect();
        assert_eq!(
            kinds,
            [
                (FindingKind::BlockedNavigation, 0),
                (FindingKind::BlockedNavigation, 0)
            ]
        );
        assert!(result.findings[0].message.contains("ads.example"));
        assert!(result.findings[1].message.contains("evil.example"));
        // The model is told about both.
        let seen = model.seen.lock().unwrap();
        assert!(
            seen[0].contains("tried to go to https://ads.example/"),
            "{seen:?}"
        );
        assert!(
            seen[1].contains("failed: navigation to https://evil.example/ blocked"),
            "{seen:?}"
        );
    }
}
