//! Running a plan: every browser in parallel, goals in order within each.

use crate::agent::{run_goal, GoalEnv, GoalResult};
use crate::plan::{Mode, Plan};
use crate::secrets::Secrets;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use testarena_ai::{ModelProvider, Verdict};
use testarena_driver::{BrowserDriver, Engine, LaunchOptions, Viewport};

/// Something that happened during a run, for live progress in the app.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Progress {
    /// A browser was launched (or failed to launch: see `BrowserFinished`).
    BrowserStarted { engine: Engine },
    GoalStarted {
        engine: Engine,
        goal_index: usize,
        goal: String,
    },
    /// One agent step finished.
    Step {
        engine: Engine,
        goal_index: usize,
        step: u32,
        url: String,
        title: String,
        /// Relative to the run folder, like in the report.
        screenshot: Option<String>,
        /// What the agent did, in a few words.
        summary: String,
        ok: bool,
    },
    GoalFinished {
        engine: Engine,
        goal_index: usize,
        verdict: Verdict,
        reason: String,
    },
    BrowserFinished {
        engine: Engine,
        error: Option<String>,
    },
}

/// Receives [`Progress`] events; called from the browsers' tasks.
#[derive(Clone)]
pub struct ProgressSink(pub Arc<dyn Fn(Progress) + Send + Sync>);

impl ProgressSink {
    pub fn new(f: impl Fn(Progress) + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }
    fn send(&self, event: Progress) {
        (self.0)(event)
    }
}

impl std::fmt::Debug for ProgressSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ProgressSink")
    }
}

/// Options that come from the command line or the app, not the plan.
#[derive(Debug, Clone)]
pub struct RunOptions {
    pub headless: bool,
    /// Overrides the plan's viewport.
    pub viewport: Option<Viewport>,
    /// Record video / a trace even if the plan does not ask for it.
    pub video: bool,
    pub trace: bool,
    /// Run folder for evidence. Each browser saves its screenshots in a
    /// sub-folder named after the engine. `None` saves nothing.
    pub artifacts: Option<PathBuf>,
    /// Live progress events; `None` sends none.
    pub progress: Option<ProgressSink>,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            headless: true,
            viewport: None,
            video: false,
            trace: false,
            artifacts: None,
            progress: None,
        }
    }
}

/// Everything that happened in one browser.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct BrowserResult {
    pub engine: Engine,
    #[serde(default = "desktop")]
    pub viewport: Viewport,
    /// Recordings relative to the run folder, e.g. `chromium/video.webm`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<String>,
    /// One entry per plan goal, in plan order.
    pub goals: Vec<GoalResult>,
    /// Set when the browser could not be launched or the run broke down.
    pub error: Option<String>,
}

impl BrowserResult {
    /// True when the browser ran and every goal passed.
    pub fn passed(&self) -> bool {
        self.error.is_none() && self.goals.iter().all(|g| g.verdict == Verdict::Pass)
    }

    /// Steps taken across all goals.
    pub fn steps(&self) -> usize {
        self.goals.iter().map(|g| g.steps.len()).sum()
    }
}

fn desktop() -> Viewport {
    Viewport::DESKTOP
}

/// Run every goal of `plan`, in order, in one `engine` session.
///
/// The browser opens `base_url` once; goals then run one after another in the
/// same session, so a "log in" goal leaves the next goal logged in. The plan's
/// step budget is shared by all goals; goals left when it runs out are
/// reported as blocked.
pub async fn run_browser(
    driver: &dyn BrowserDriver,
    model: &dyn ModelProvider,
    plan: &Plan,
    engine: Engine,
    opts: &RunOptions,
    secrets: &Secrets,
) -> BrowserResult {
    let result = run_browser_inner(driver, model, plan, engine, opts, secrets).await;
    if let Some(p) = &opts.progress {
        p.send(Progress::BrowserFinished {
            engine,
            error: result.error.clone(),
        });
    }
    result
}

async fn run_browser_inner(
    driver: &dyn BrowserDriver,
    model: &dyn ModelProvider,
    plan: &Plan,
    engine: Engine,
    opts: &RunOptions,
    secrets: &Secrets,
) -> BrowserResult {
    let progress = opts.progress.as_ref();
    let send = |event: Progress| {
        if let Some(p) = progress {
            p.send(event);
        }
    };
    let finished = |goal_index: usize, g: &GoalResult| {
        send(Progress::GoalFinished {
            engine,
            goal_index,
            verdict: g.verdict,
            reason: g.reason.clone(),
        })
    };
    send(Progress::BrowserStarted { engine });
    let scope = plan.scope();
    let evidence_dir = opts.artifacts.as_ref().and_then(|root| {
        let dir = root.join(engine.to_string());
        match std::fs::create_dir_all(&dir) {
            Ok(()) => Some(dir),
            Err(e) => {
                tracing::warn!(%engine, "cannot create {}: {e}; no screenshots", dir.display());
                None
            }
        }
    });
    let viewport = opts.viewport.unwrap_or(plan.viewport);
    let audited = plan
        .checks
        .accessibility
        .then(|| std::sync::Mutex::new(std::collections::HashSet::new()));
    let mut result = BrowserResult {
        engine,
        viewport,
        video: None,
        trace: None,
        goals: Vec::new(),
        error: None,
    };
    let cost_limit = match plan.cost_limit(model.name()) {
        Ok(limit) => limit,
        Err(e) => {
            result.error = Some(e);
            return result;
        }
    };

    let session = match driver
        .launch(LaunchOptions {
            engine,
            headless: opts.headless,
            viewport,
            allowed_origins: scope.origins().to_vec(),
            record_video: evidence_dir
                .as_ref()
                .filter(|_| opts.video || plan.evidence.video)
                .cloned(),
            trace: evidence_dir.is_some() && (opts.trace || plan.evidence.trace),
        })
        .await
    {
        Ok(s) => s,
        Err(e) => {
            result.error = Some(format!("could not launch {engine}: {e}"));
            return result;
        }
    };

    if let Err(e) = driver.goto(&session, &plan.base_url).await {
        result.error = Some(format!("could not open {}: {e}", plan.base_url));
    } else {
        let explore = plan.mode == Mode::Explore;
        let mut remaining = plan.budget.max_steps;
        for (goal_index, goal) in plan.goals.iter().enumerate() {
            // Exploration always uses its whole allowance, so split what is
            // left evenly over the focus areas still to explore.
            let allowance = if explore {
                (remaining / (plan.goals.len() - goal_index) as u32).max(1)
            } else {
                remaining
            };
            if remaining == 0 {
                result.goals.push(GoalResult::not_run(
                    goal,
                    Verdict::Blocked,
                    "step budget spent on earlier goals",
                ));
                finished(goal_index, &result.goals[goal_index]);
                continue;
            }
            if cost_limit.is_some_and(|l| l.reached(model.usage())) {
                result.goals.push(GoalResult::not_run(
                    goal,
                    Verdict::Blocked,
                    "cost budget spent on earlier goals",
                ));
                finished(goal_index, &result.goals[goal_index]);
                continue;
            }
            send(Progress::GoalStarted {
                engine,
                goal_index,
                goal: goal.clone(),
            });
            let on_step = |s: &crate::agent::StepRecord| {
                send(Progress::Step {
                    engine,
                    goal_index,
                    step: s.index,
                    url: s.url.clone(),
                    title: s.title.clone(),
                    screenshot: s.screenshot.clone(),
                    summary: crate::report::describe(&s.decision),
                    ok: s.ok,
                })
            };
            match run_goal(
                driver,
                model,
                &session,
                goal,
                GoalEnv {
                    max_steps: allowance,
                    secrets,
                    scope: &scope,
                    evidence_dir: evidence_dir.as_deref(),
                    goal_index,
                    explore,
                    cost_limit,
                    audited: audited.as_ref(),
                    on_step: progress.map(|_| &on_step as &(dyn Fn(&_) + Send + Sync)),
                },
            )
            .await
            {
                Ok(g) => {
                    remaining = remaining.saturating_sub(g.steps.len() as u32);
                    result.goals.push(g);
                    finished(goal_index, &result.goals[goal_index]);
                }
                Err(e) => {
                    // The model or the browser broke down; the rest cannot run.
                    result.error = Some(e.to_string());
                    result.goals.push(GoalResult::not_run(
                        goal,
                        Verdict::Blocked,
                        &format!("run error: {e}"),
                    ));
                    finished(goal_index, &result.goals[goal_index]);
                    break;
                }
            }
        }
        // Goals skipped after a run error still get a row.
        for (goal_index, goal) in plan.goals.iter().enumerate().skip(result.goals.len()) {
            result.goals.push(GoalResult::not_run(
                goal,
                Verdict::Blocked,
                "not run after an earlier error",
            ));
            finished(goal_index, &result.goals[goal_index]);
        }
    }

    let trace_path = evidence_dir
        .as_ref()
        .filter(|_| opts.trace || plan.evidence.trace)
        .map(|d| d.join("trace.zip"));
    match driver.close(&session, trace_path.as_deref()).await {
        Ok(files) => {
            // Paths in the report are relative to the run folder.
            let rel = |p: Option<PathBuf>| {
                p.and_then(|p| {
                    p.file_name()
                        .map(|f| format!("{engine}/{}", f.to_string_lossy()))
                })
            };
            result.video = rel(files.video);
            result.trace = rel(files.trace);
        }
        Err(e) => tracing::warn!(%engine, "closing session failed: {e}"),
    }
    result
}

/// Run `plan` in all its browsers at once, one tokio task per engine.
///
/// Results come back in the plan's browser order. A task that panics is
/// reported as a browser error rather than taking the whole run down.
pub async fn run_plan(
    driver: Arc<dyn BrowserDriver>,
    model: Arc<dyn ModelProvider>,
    plan: Arc<Plan>,
    opts: RunOptions,
    secrets: Arc<Secrets>,
) -> Vec<BrowserResult> {
    let mut tasks = tokio::task::JoinSet::new();
    for (index, engine) in plan.browsers.iter().copied().enumerate() {
        let (driver, model, plan, secrets, opts) = (
            driver.clone(),
            model.clone(),
            plan.clone(),
            secrets.clone(),
            opts.clone(),
        );
        tasks.spawn(async move {
            let result = run_browser(
                driver.as_ref(),
                model.as_ref(),
                &plan,
                engine,
                &opts,
                &secrets,
            )
            .await;
            (index, result)
        });
    }

    let mut results: Vec<Option<BrowserResult>> = vec![None; plan.browsers.len()];
    while let Some(joined) = tasks.join_next().await {
        match joined {
            Ok((index, result)) => results[index] = Some(result),
            Err(e) => tracing::error!("browser task failed: {e}"),
        }
    }
    results
        .into_iter()
        .zip(&plan.browsers)
        .map(|(r, &engine)| {
            r.unwrap_or_else(|| BrowserResult {
                engine,
                viewport: opts.viewport.unwrap_or(plan.viewport),
                video: None,
                trace: None,
                goals: Vec::new(),
                error: Some("the browser task crashed".into()),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tests::FakeDriver;
    use testarena_ai::{Action, AgentDecision, ScriptedProvider};

    fn plan(max_steps: u32, goals: &[&str]) -> Plan {
        let goals = goals
            .iter()
            .map(|g| format!("  - {g}\n"))
            .collect::<String>();
        Plan::from_yaml(&format!(
            "name: t\nbase_url: http://localhost/\nbudget: {{ max_steps: {max_steps} }}\ngoals:\n{goals}"
        ))
        .unwrap()
    }

    fn click() -> AgentDecision {
        AgentDecision::Act {
            action: Action::Click {
                element: "e1".into(),
            },
            reason: "r".into(),
        }
    }

    fn finish(verdict: Verdict) -> AgentDecision {
        AgentDecision::Finish {
            verdict,
            reason: "done".into(),
        }
    }

    #[tokio::test]
    async fn runs_goals_in_order_in_one_session() {
        let driver = FakeDriver::default();
        let model = ScriptedProvider::new([click(), finish(Verdict::Pass), finish(Verdict::Fail)]);
        let r = run_browser(
            &driver,
            &model,
            &plan(10, &["first", "second"]),
            Engine::Chromium,
            &RunOptions::default(),
            &Secrets::default(),
        )
        .await;
        assert!(r.error.is_none());
        assert_eq!(r.goals.len(), 2);
        assert_eq!(r.goals[0].goal, "first");
        assert_eq!(r.goals[0].verdict, Verdict::Pass);
        assert_eq!(r.goals[1].verdict, Verdict::Fail);
        assert!(!r.passed());
        assert_eq!(*driver.launches.lock().unwrap(), 1);
        assert_eq!(*driver.closes.lock().unwrap(), 1);
        assert_eq!(
            driver.visited.lock().unwrap().as_slice(),
            ["http://localhost/"]
        );
    }

    #[tokio::test]
    async fn sends_progress_for_goals_and_steps() {
        let driver = FakeDriver::default();
        // Goal 1 takes two steps; goal 2 gets no budget left and is blocked.
        let model = ScriptedProvider::new([click(), finish(Verdict::Pass)]);
        let events = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = {
            let events = events.clone();
            ProgressSink::new(move |e| events.lock().unwrap().push(e))
        };
        let opts = RunOptions {
            progress: Some(sink),
            ..RunOptions::default()
        };
        let r = run_browser(
            &driver,
            &model,
            &plan(2, &["first", "second"]),
            Engine::Webkit,
            &opts,
            &Secrets::default(),
        )
        .await;
        assert_eq!(r.goals[1].verdict, Verdict::Blocked);
        let events = events.lock().unwrap();
        let kinds: Vec<String> = events
            .iter()
            .map(|e| match e {
                Progress::BrowserStarted { .. } => "browser".into(),
                Progress::GoalStarted { goal_index, .. } => format!("start {goal_index}"),
                Progress::Step {
                    goal_index, step, ..
                } => format!("step {goal_index}.{step}"),
                Progress::GoalFinished {
                    goal_index,
                    verdict,
                    ..
                } => format!("end {goal_index} {verdict:?}"),
                Progress::BrowserFinished { error, .. } => format!("done {}", error.is_some()),
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "browser",
                "start 0",
                "step 0.0",
                "step 0.1",
                "end 0 Pass",
                "end 1 Blocked",
                "done false"
            ]
        );
        match &events[2] {
            Progress::Step {
                engine, summary, ..
            } => {
                assert_eq!(*engine, Engine::Webkit);
                assert!(summary.starts_with("Click e1"), "{summary}");
            }
            other => panic!("unexpected {other:?}"),
        }
        // Events serialize with a `type` tag for the app.
        let json = serde_json::to_value(&events[0]).unwrap();
        assert_eq!(json["type"], "browser_started");
        assert_eq!(json["engine"], "webkit");
    }

    #[tokio::test]
    async fn traces_are_saved_in_the_browser_folder() {
        let dir = std::env::temp_dir().join(format!("ta-trace-{}", std::process::id()));
        let driver = FakeDriver::default();
        let model = ScriptedProvider::new([finish(Verdict::Pass)]);
        let opts = RunOptions {
            artifacts: Some(dir.clone()),
            trace: true,
            ..RunOptions::default()
        };
        let r = run_browser(
            &driver,
            &model,
            &plan(5, &["g"]),
            Engine::Firefox,
            &opts,
            &Secrets::default(),
        )
        .await;
        assert_eq!(r.trace.as_deref(), Some("firefox/trace.zip"));
        assert_eq!(r.video, None);
        // Without a run folder nothing is recorded.
        let r = run_browser(
            &driver,
            &ScriptedProvider::new([finish(Verdict::Pass)]),
            &plan(5, &["g"]),
            Engine::Firefox,
            &RunOptions {
                trace: true,
                ..RunOptions::default()
            },
            &Secrets::default(),
        )
        .await;
        assert_eq!(r.trace, None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn the_plan_viewport_is_used_unless_overridden() {
        let driver = FakeDriver::default();
        let model = ScriptedProvider::new([finish(Verdict::Pass), finish(Verdict::Pass)]);
        let mut p = plan(10, &["first"]);
        p.viewport = Viewport::PHONE;
        let r = run_browser(
            &driver,
            &model,
            &p,
            Engine::Webkit,
            &RunOptions::default(),
            &Secrets::default(),
        )
        .await;
        assert_eq!(r.viewport, Viewport::PHONE);
        let opts = RunOptions {
            viewport: Some(Viewport::TABLET),
            ..RunOptions::default()
        };
        let r = run_browser(
            &driver,
            &model,
            &p,
            Engine::Webkit,
            &opts,
            &Secrets::default(),
        )
        .await;
        assert_eq!(r.viewport, Viewport::TABLET);
        assert_eq!(
            *driver.viewports.lock().unwrap(),
            [Viewport::PHONE, Viewport::TABLET]
        );
    }

    #[tokio::test]
    async fn cost_budget_stops_model_calls_across_goals() {
        let driver = FakeDriver::default();
        // $1 per million input tokens; each call "uses" 400k tokens = $0.40.
        let model =
            ScriptedProvider::new((0..10).map(|_| click())).with_tokens_per_call(400_000, 0);
        let mut p = plan(10, &["first", "second"]);
        p.budget.max_cost_usd = Some(1.0);
        p.budget.price = Some(testarena_ai::Price {
            input_per_mtok: 1.0,
            output_per_mtok: 0.0,
        });
        let r = run_browser(
            &driver,
            &model,
            &p,
            Engine::Chromium,
            &RunOptions::default(),
            &Secrets::default(),
        )
        .await;
        assert!(r.error.is_none(), "{:?}", r.error);
        // After $0.40 and $0.80, a third call at the $0.40 average would
        // make $1.20 >= $1.00, so the run stops before making it.
        assert_eq!(model.usage().calls, 2);
        assert_eq!(r.goals[0].verdict, Verdict::Blocked);
        assert!(
            r.goals[0].reason.contains("cost budget of $1.00"),
            "{}",
            r.goals[0].reason
        );
        assert!(r.goals[1].reason.contains("cost budget spent"));
    }

    #[tokio::test]
    async fn a_cost_cap_without_a_price_is_a_browser_error() {
        let driver = FakeDriver::default();
        let model = ScriptedProvider::new([]); // named "scripted", which is not a provider/model spec
        let mut p = plan(10, &["first"]);
        p.budget.max_cost_usd = Some(1.0);
        let r = run_browser(
            &driver,
            &model,
            &p,
            Engine::Chromium,
            &RunOptions::default(),
            &Secrets::default(),
        )
        .await;
        assert!(r.error.unwrap().contains("budget.price"));
        assert_eq!(*driver.launches.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn step_budget_is_shared_across_goals() {
        let driver = FakeDriver::default();
        // The first goal clicks forever and eats the whole budget.
        let model = ScriptedProvider::new((0..10).map(|_| click()));
        let r = run_browser(
            &driver,
            &model,
            &plan(3, &["first", "second"]),
            Engine::Firefox,
            &RunOptions::default(),
            &Secrets::default(),
        )
        .await;
        assert_eq!(r.steps(), 3);
        assert_eq!(r.goals[0].verdict, Verdict::Blocked);
        assert_eq!(r.goals[1].verdict, Verdict::Blocked);
        assert!(r.goals[1].reason.contains("budget"));
        assert!(r.goals[1].steps.is_empty());
    }

    #[tokio::test]
    async fn all_pass_means_passed() {
        let driver = FakeDriver::default();
        let model = ScriptedProvider::new([finish(Verdict::Pass), finish(Verdict::Pass)]);
        let r = run_browser(
            &driver,
            &model,
            &plan(5, &["a", "b"]),
            Engine::Chromium,
            &RunOptions::default(),
            &Secrets::default(),
        )
        .await;
        assert!(r.passed());
    }

    #[tokio::test]
    async fn launch_failure_is_reported() {
        let driver = FakeDriver {
            fail_launch: true,
            ..Default::default()
        };
        let model = ScriptedProvider::new([]);
        let r = run_browser(
            &driver,
            &model,
            &plan(5, &["a"]),
            Engine::Webkit,
            &RunOptions::default(),
            &Secrets::default(),
        )
        .await;
        assert!(r.error.unwrap().contains("could not launch webkit"));
        assert!(r.goals.is_empty());
    }

    #[tokio::test]
    async fn browsers_run_in_parallel_and_keep_plan_order() {
        // Each launch waits until all three browsers are launching, which only
        // happens if they run concurrently; otherwise launch times out.
        let driver = Arc::new(FakeDriver {
            launch_barrier: Some(tokio::sync::Barrier::new(3)),
            ..Default::default()
        });
        let model = Arc::new(ScriptedProvider::new((0..3).map(|_| finish(Verdict::Pass))));
        let plan = Plan::from_yaml(
            "name: t\nbase_url: http://localhost/\nbrowsers: [webkit, chromium, firefox]\ngoals: [a]",
        )
        .unwrap();
        let results = run_plan(
            driver,
            model,
            Arc::new(plan),
            RunOptions::default(),
            Arc::default(),
        )
        .await;
        let engines: Vec<_> = results.iter().map(|r| r.engine).collect();
        assert_eq!(engines, [Engine::Webkit, Engine::Chromium, Engine::Firefox]);
        for r in &results {
            assert!(r.passed(), "{r:?}");
        }
    }

    #[tokio::test]
    async fn screenshots_are_saved_per_goal_and_step() {
        let root = std::env::temp_dir().join(format!("testarena-evidence-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let driver = FakeDriver::default();
        let model = ScriptedProvider::new([click(), finish(Verdict::Pass), finish(Verdict::Pass)]);
        let opts = RunOptions {
            artifacts: Some(root.clone()),
            ..Default::default()
        };
        let r = run_browser(
            &driver,
            &model,
            &plan(10, &["a", "b"]),
            Engine::Firefox,
            &opts,
            &Secrets::default(),
        )
        .await;
        let shots: Vec<_> = r
            .goals
            .iter()
            .flat_map(|g| &g.steps)
            .map(|s| s.screenshot.clone().unwrap())
            .collect();
        assert_eq!(
            shots,
            [
                "firefox/g01-s01.png",
                "firefox/g01-s02.png",
                "firefox/g02-s01.png"
            ]
        );
        for shot in &shots {
            assert!(root.join(shot).is_file(), "{shot} missing");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test]
    async fn no_artifacts_means_no_screenshots() {
        let driver = FakeDriver::default();
        let model = ScriptedProvider::new([finish(Verdict::Pass)]);
        let r = run_browser(
            &driver,
            &model,
            &plan(10, &["a"]),
            Engine::Chromium,
            &RunOptions::default(),
            &Secrets::default(),
        )
        .await;
        assert!(r.goals[0].steps[0].screenshot.is_none());
    }

    #[tokio::test]
    async fn explore_budget_is_split_over_focus_areas() {
        let driver = FakeDriver::default();
        let wait = || AgentDecision::Act {
            action: Action::Wait { ms: 1 },
            reason: "r".into(),
        };
        let model = ScriptedProvider::new((0..20).map(|_| wait()));
        let plan = Plan::from_yaml(
            "name: t\nbase_url: http://localhost/\nmode: explore\nbudget: { max_steps: 10 }\ngoals: [Cart, Search, Account]",
        )
        .unwrap();
        let r = run_browser(
            &driver,
            &model,
            &plan,
            Engine::Chromium,
            &RunOptions::default(),
            &Secrets::default(),
        )
        .await;
        let steps: Vec<_> = r.goals.iter().map(|g| g.steps.len()).collect();
        assert_eq!(steps, [3, 3, 4]);
        assert!(r.passed());
    }
}
