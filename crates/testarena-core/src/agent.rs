//! The observe → decide → act → verify loop for one goal in one browser.

use crate::plan::CostLimit;
use crate::scope::Scope;
use crate::secrets::Secrets;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;
use testarena_ai::{Action, AgentContext, AgentDecision, ModelProvider, Severity, Verdict};
use testarena_driver::{
    A11yViolation, ActionOutcome, BrowserDriver, DriverError, PageEvent, SessionId,
};

/// One completed step of the loop.
#[derive(Debug, Clone, Serialize, Deserialize)]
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
    /// Stable locator of the element acted on, for test export.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<String>,
}

/// Something worth a tester's attention that the run itself detected, apart
/// from the model's verdict.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub kind: FindingKind,
    /// Index of the step during which it was detected.
    pub step: u32,
    pub message: String,
    /// Set for bugs the model reported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingKind {
    /// A bug the model reported.
    Bug,
    /// An uncaught exception in the page.
    PageError,
    /// A 5xx response from the server.
    HttpError,
    /// The page or the agent tried to leave the plan's allowed origins.
    BlockedNavigation,
    /// An axe-core accessibility rule (WCAG 2.1 A/AA) broken on a page.
    Accessibility,
}

impl FindingKind {
    /// Whether this kind means the app is broken (as opposed to the run
    /// being steered, like a blocked navigation).
    pub fn is_issue(self) -> bool {
        matches!(self, Self::Bug | Self::PageError | Self::HttpError)
    }
}

/// Collects findings, dropping repeats of the same kind and message.
#[derive(Default)]
struct Findings(Vec<Finding>);

impl Findings {
    fn add(&mut self, kind: FindingKind, step: u32, message: String, severity: Option<Severity>) {
        if !self
            .0
            .iter()
            .any(|f| f.kind == kind && f.message == message)
        {
            self.0.push(Finding {
                kind,
                step,
                message,
                severity,
            });
        }
    }

    fn issues(&self) -> usize {
        self.0.iter().filter(|f| f.kind.is_issue()).count()
    }
}

/// Result of testing one goal in one browser session.
#[derive(Debug, Clone, Serialize, Deserialize)]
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
#[derive(Clone, Copy)]
pub struct GoalEnv<'a> {
    /// Steps this goal may take.
    pub max_steps: u32,
    pub secrets: &'a Secrets,
    pub scope: &'a Scope,
    /// Folder for this browser's screenshots; `None` takes none.
    pub evidence_dir: Option<&'a Path>,
    /// Position of the goal in the plan, for file names.
    pub goal_index: usize,
    /// Exploration mode: report bugs, verdict from what was found.
    pub explore: bool,
    /// Spending cap, checked against the model's total usage before each call.
    pub cost_limit: Option<CostLimit>,
    /// Pages already scanned for accessibility in this browser; `None`
    /// turns the scan off.
    pub audited: Option<&'a Mutex<HashSet<String>>>,
    /// Called after each step, for live progress.
    pub on_step: Option<&'a (dyn Fn(&StepRecord) + Send + Sync)>,
    /// The kind of user to play (`name: description`), or `None`.
    pub persona: Option<&'a str>,
}

impl std::fmt::Debug for GoalEnv<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GoalEnv")
            .field("max_steps", &self.max_steps)
            .field("evidence_dir", &self.evidence_dir)
            .field("goal_index", &self.goal_index)
            .field("explore", &self.explore)
            .field("persona", &self.persona)
            .field("cost_limit", &self.cost_limit)
            .field("on_step", &self.on_step.is_some())
            .finish_non_exhaustive()
    }
}

fn notify(env: &GoalEnv<'_>, steps: &[StepRecord]) {
    if let (Some(on_step), Some(step)) = (env.on_step, steps.last()) {
        on_step(step);
    }
}

/// Most pages scanned for accessibility per browser.
pub const MAX_AUDITED_PAGES: usize = 50;

/// `https://shop.test/cart?x=1#top` -> `/cart?x=1`.
fn page_path(url: &str) -> &str {
    let url = url.split('#').next().unwrap_or(url);
    match url.find("://") {
        Some(i) => url[i + 3..].find('/').map_or("/", |j| &url[i + 3 + j..]),
        None => url,
    }
}

fn a11y_severity(impact: Option<&str>) -> Severity {
    match impact {
        Some("critical" | "serious") => Severity::High,
        Some("minor") => Severity::Low,
        _ => Severity::Medium,
    }
}

fn a11y_message(v: &A11yViolation, path: &str) -> String {
    let example = v
        .targets
        .first()
        .map(|t| format!(", e.g. `{t}`"))
        .unwrap_or_default();
    format!(
        "{} ({}): {} element(s) on {path}{example}",
        v.help, v.id, v.nodes
    )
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
        explore,
        cost_limit,
        audited,
        on_step: _,
        persona,
    } = env;
    let mut steps = Vec::new();
    let mut history = Vec::new();
    let mut findings = Findings::default();

    let mut out_of_money = None;
    for index in 0..max_steps {
        if let Some(limit) = cost_limit.filter(|l| l.reached(model.usage())) {
            out_of_money = Some(limit.max_usd);
            break;
        }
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
        // Check each new http(s) page once per browser.
        if let Some(seen) = audited {
            let key = obs.url.split('#').next().unwrap_or_default().to_string();
            let fresh = key.starts_with("http") && {
                let mut seen = seen.lock().unwrap_or_else(|e| e.into_inner());
                seen.len() < MAX_AUDITED_PAGES && seen.insert(key)
            };
            if fresh {
                match driver.audit_accessibility(session).await {
                    Ok(violations) => {
                        let path = page_path(&obs.url).to_string();
                        for v in &violations {
                            findings.add(
                                FindingKind::Accessibility,
                                index,
                                secrets.mask(&a11y_message(v, &path)),
                                Some(a11y_severity(v.impact.as_deref())),
                            );
                        }
                    }
                    Err(e) => tracing::warn!(url = %obs.url, "accessibility scan failed: {e}"),
                }
            }
        }
        for event in &mut obs.events {
            event.message = secrets.mask(&event.message);
            match event.kind.as_str() {
                "blocked" => {
                    history.push(format!(
                        "note: the page tried to go to {} and was stopped (outside the sites under test)",
                        event.message
                    ));
                    findings.add(
                        FindingKind::BlockedNavigation,
                        index,
                        format!("navigation to {} blocked", event.message),
                        None,
                    );
                }
                "pageerror" => findings.add(
                    FindingKind::PageError,
                    index,
                    format!("uncaught error: {}", event.message),
                    None,
                ),
                "http" if event.message.starts_with('5') => findings.add(
                    FindingKind::HttpError,
                    index,
                    format!("server error: {}", event.message),
                    None,
                ),
                _ => {}
            }
        }

        // Decide
        let ctx = AgentContext {
            goal: goal.to_string(),
            url: obs.url.clone(),
            snapshot: obs.snapshot.clone(),
            history: history.clone(),
            explore,
            persona: persona.map(str::to_string),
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
                    locator: None,
                });
                notify(&env, &steps);
                let (verdict, reason) = if explore && findings.issues() > 0 {
                    (
                        Verdict::Fail,
                        format!("{reason} ({} issue(s) found)", findings.issues()),
                    )
                } else {
                    (*verdict, reason.clone())
                };
                return Ok(GoalResult {
                    goal: goal.to_string(),
                    verdict,
                    reason,
                    steps,
                    findings: findings.0,
                });
            }
            AgentDecision::Report { bug, severity } => {
                let bug = secrets.mask(bug);
                tracing::info!(goal, ?severity, "bug reported");
                findings.add(FindingKind::Bug, index, bug.clone(), Some(*severity));
                history.push(format!("{index}: reported bug ({severity:?}): {bug}"));
                steps.push(StepRecord {
                    index,
                    url: obs.url,
                    title: obs.title,
                    screenshot,
                    decision: decision.clone(),
                    ok: true,
                    error: None,
                    events: obs.events,
                    locator: None,
                });
                notify(&env, &steps);
            }
            AgentDecision::Act { action, reason } => {
                // Act: check the scope, then fill `{{NAME}}` placeholders
                // only at the last moment.
                let checked = match action {
                    Action::Navigate { url } => scope
                        .check_navigation(&obs.url, url)
                        .map(|url| Action::Navigate { url })
                        .inspect_err(|e| {
                            findings.add(FindingKind::BlockedNavigation, index, e.clone(), None)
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
                        locator: None,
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
                    locator: outcome.locator,
                });
                notify(&env, &steps);
            }
        }
    }

    // Out of steps or money. For exploration that is the normal end.
    let spent = match out_of_money {
        Some(max) => format!("cost budget of ${max:.2} spent"),
        None => format!("step budget of {max_steps} spent"),
    };
    let taken = steps.len();
    let (verdict, reason) = match (explore, findings.issues()) {
        (true, 0) => (
            Verdict::Pass,
            format!("explored for {taken} step(s); nothing broken found"),
        ),
        (true, n) => (
            Verdict::Fail,
            format!("explored for {taken} step(s); {n} issue(s) found"),
        ),
        (false, _) => (
            Verdict::Blocked,
            format!("{spent} before the goal finished"),
        ),
    };
    Ok(GoalResult {
        goal: goal.to_string(),
        verdict,
        reason,
        steps,
        findings: findings.0,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use async_trait::async_trait;
    use testarena_ai::ScriptedProvider;
    use testarena_driver::{LaunchOptions, Observation};

    pub(crate) fn env<'a>(max_steps: u32, secrets: &'a Secrets, scope: &'a Scope) -> GoalEnv<'a> {
        GoalEnv {
            max_steps,
            secrets,
            scope,
            evidence_dir: None,
            goal_index: 0,
            explore: false,
            cost_limit: None,
            audited: None,
            on_step: None,
            persona: None,
        }
    }

    /// A fake browser that records what it is asked to do.
    #[derive(Default)]
    pub(crate) struct FakeDriver {
        pub actions: Mutex<Vec<Action>>,
        pub visited: Mutex<Vec<String>>,
        pub launches: Mutex<u32>,
        pub viewports: Mutex<Vec<testarena_driver::Viewport>>,
        /// What the accessibility audit reports, and how often it ran.
        pub a11y: Mutex<Vec<A11yViolation>>,
        pub audits: Mutex<u32>,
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
        async fn launch(&self, opts: LaunchOptions) -> Result<SessionId, DriverError> {
            self.viewports.lock().unwrap().push(opts.viewport);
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
                locator: None,
            })
        }
        async fn close(
            &self,
            _: &SessionId,
            trace_path: Option<&Path>,
        ) -> Result<testarena_driver::SessionArtifacts, DriverError> {
            *self.closes.lock().unwrap() += 1;
            Ok(testarena_driver::SessionArtifacts {
                video: None,
                trace: trace_path.map(Path::to_path_buf),
            })
        }

        async fn audit_accessibility(
            &self,
            _: &SessionId,
        ) -> Result<Vec<A11yViolation>, DriverError> {
            *self.audits.lock().unwrap() += 1;
            Ok(self.a11y.lock().unwrap().clone())
        }
    }

    #[test]
    fn page_paths_and_severities() {
        assert_eq!(page_path("https://shop.test/cart?x=1#top"), "/cart?x=1");
        assert_eq!(page_path("http://localhost:3000"), "/");
        assert_eq!(a11y_severity(Some("serious")), Severity::High);
        assert_eq!(a11y_severity(Some("minor")), Severity::Low);
        assert_eq!(a11y_severity(None), Severity::Medium);
    }

    #[tokio::test]
    async fn each_page_is_audited_once_and_findings_do_not_fail_exploration() {
        let driver = FakeDriver::default();
        driver.a11y.lock().unwrap().push(A11yViolation {
            id: "image-alt".into(),
            impact: Some("critical".into()),
            help: "Images must have alternate text".into(),
            help_url: String::new(),
            nodes: 2,
            targets: vec!["img.logo".into()],
        });
        let waits = (0..3).map(|_| AgentDecision::Act {
            action: Action::Wait { ms: 1 },
            reason: "look".into(),
        });
        let model = ScriptedProvider::new(waits);
        let (secrets, scope) = (Secrets::default(), Scope::default());
        let seen = Mutex::new(HashSet::new());
        let result = run_goal(
            &driver,
            &model,
            &SessionId("fake-1".into()),
            "Explore",
            GoalEnv {
                audited: Some(&seen),
                explore: true,
                ..env(3, &secrets, &scope)
            },
        )
        .await
        .unwrap();
        // Three steps on the same page: one scan.
        assert_eq!(*driver.audits.lock().unwrap(), 1);
        assert_eq!(result.findings.len(), 1);
        let f = &result.findings[0];
        assert_eq!(f.kind, FindingKind::Accessibility);
        assert_eq!(f.severity, Some(Severity::High));
        assert!(
            f.message.contains("(image-alt): 2 element(s) on /"),
            "{}",
            f.message
        );
        assert!(f.message.contains("`img.logo`"));
        assert_eq!(result.verdict, Verdict::Pass);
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

    fn report(bug: &str) -> AgentDecision {
        AgentDecision::Report {
            bug: bug.into(),
            severity: Severity::High,
        }
    }

    fn wait() -> AgentDecision {
        AgentDecision::Act {
            action: Action::Wait { ms: 1 },
            reason: "look around".into(),
        }
    }

    fn explore_env<'a>(max_steps: u32, secrets: &'a Secrets, scope: &'a Scope) -> GoalEnv<'a> {
        GoalEnv {
            explore: true,
            ..env(max_steps, secrets, scope)
        }
    }

    #[tokio::test]
    async fn exploring_collects_bugs_and_page_failures() {
        let driver = FakeDriver::default();
        driver.pending_events.lock().unwrap().extend([
            PageEvent {
                kind: "pageerror".into(),
                message: "TypeError: x is undefined".into(),
            },
            PageEvent {
                kind: "pageerror".into(),
                message: "TypeError: x is undefined".into(),
            },
            PageEvent {
                kind: "http".into(),
                message: "503 GET http://localhost/api/cart".into(),
            },
            PageEvent {
                kind: "http".into(),
                message: "404 GET http://localhost/favicon.ico".into(),
            },
        ]);
        let model = ScriptedProvider::new([
            wait(),
            report("Cart total ignores quantity"),
            report("Cart total ignores quantity"),
            wait(),
        ]);
        let (secrets, scope) = (Secrets::default(), Scope::default());
        let session = SessionId("fake-1".into());
        let result = run_goal(
            &driver,
            &model,
            &session,
            "Explore",
            explore_env(4, &secrets, &scope),
        )
        .await
        .unwrap();

        assert_eq!(result.verdict, Verdict::Fail);
        assert!(result.reason.contains("3 issue(s)"), "{}", result.reason);
        let kinds: Vec<_> = result.findings.iter().map(|f| f.kind).collect();
        assert_eq!(
            kinds,
            [
                FindingKind::PageError,
                FindingKind::HttpError,
                FindingKind::Bug
            ]
        );
        assert_eq!(result.findings[2].severity, Some(Severity::High));
        assert_eq!(result.findings[2].step, 1);
    }

    #[tokio::test]
    async fn exploring_without_problems_passes_when_the_budget_ends() {
        let driver = FakeDriver::default();
        let model = ScriptedProvider::new((0..3).map(|_| wait()));
        let (secrets, scope) = (Secrets::default(), Scope::default());
        let session = SessionId("fake-1".into());
        let result = run_goal(
            &driver,
            &model,
            &session,
            "Explore",
            explore_env(3, &secrets, &scope),
        )
        .await
        .unwrap();
        assert_eq!(result.verdict, Verdict::Pass);
        assert!(result.reason.contains("nothing broken"));
    }

    #[tokio::test]
    async fn explore_verdict_follows_findings_not_the_model() {
        let driver = FakeDriver::default();
        let model = ScriptedProvider::new([
            report("Search returns nothing"),
            AgentDecision::Finish {
                verdict: Verdict::Pass,
                reason: "covered the site".into(),
            },
        ]);
        let (secrets, scope) = (Secrets::default(), Scope::default());
        let session = SessionId("fake-1".into());
        let result = run_goal(
            &driver,
            &model,
            &session,
            "Explore",
            explore_env(9, &secrets, &scope),
        )
        .await
        .unwrap();
        assert_eq!(result.verdict, Verdict::Fail);
        assert_eq!(result.reason, "covered the site (1 issue(s) found)");
    }

    #[tokio::test]
    async fn goal_mode_keeps_the_model_verdict_and_records_reports() {
        let driver = FakeDriver::default();
        let model = ScriptedProvider::new([
            report("Logo is blurry"),
            AgentDecision::Finish {
                verdict: Verdict::Pass,
                reason: "signed up".into(),
            },
        ]);
        let (secrets, scope) = (Secrets::default(), Scope::default());
        let session = SessionId("fake-1".into());
        let result = run_goal(
            &driver,
            &model,
            &session,
            "Sign up",
            env(9, &secrets, &scope),
        )
        .await
        .unwrap();
        assert_eq!(result.verdict, Verdict::Pass);
        assert_eq!(result.findings.len(), 1);
        assert_eq!(result.steps.len(), 2);
    }
}
