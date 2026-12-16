//! `test-arena` command-line interface.

mod secrets;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use testarena_core::{history, keychain, rundir};
use testarena_core::{
    run_plan, usage_line, BrowserResult, Plan, Progress, ProgressSink, RunOptions, RunReport,
};
use testarena_driver::BrowserDriver;
use testarena_driver::{Engine, SidecarDriver, Viewport};

const SIDECAR_MISSING: &str = "browser sidecar not found (driver/dist/index.js); in a source checkout run `cd driver && npm install && npm run build`, or pass --driver / set TESTARENA_DRIVER";

const EXAMPLE_PLAN: &str = include_str!("../../../examples/plans/smoke.yaml");

#[derive(Parser)]
#[command(
    name = "test-arena",
    version,
    about = "AI-driven cross-browser testing that runs on your machine"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Write an example plan file to get started.
    Init {
        /// Where to write the plan.
        #[arg(default_value = "test-arena/smoke.yaml")]
        path: PathBuf,
    },
    /// Check that a plan file is valid.
    Validate { plan: PathBuf },
    /// Run a plan: the AI agent works through each goal in each browser.
    ///
    /// Exits with a non-zero code when any goal does not pass.
    Run(RunArgs),
    /// Turn a passing run into a Playwright test (`*.spec.ts`).
    ///
    /// Uses the element locators recorded during the run. Secrets become
    /// `process.env.NAME` reads.
    Export {
        /// The run folder (with `report.json`) or the report file itself.
        run: PathBuf,
        /// Browser whose steps to export; by default the first that passed.
        #[arg(long)]
        browser: Option<testarena_driver::Engine>,
        /// With personas: the persona id whose steps to export; by default the
        /// first lane that passed.
        #[arg(long)]
        persona: Option<String>,
        /// Where to write the test; by default `<run folder>/<lane>.spec.ts`,
        /// e.g. `chromium.spec.ts` or `chromium-impatient.spec.ts`.
        #[arg(long, short)]
        out: Option<PathBuf>,
    },
    /// List past runs, newest first.
    History {
        /// Only runs of the plan with this name.
        #[arg(long)]
        plan: Option<String>,
        /// The runs folder whose history to show.
        #[arg(long, default_value = "test-arena-runs")]
        out: PathBuf,
        /// How many runs to list.
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    /// Manage secrets (test-account passwords and the like) in the OS keychain.
    ///
    /// Plans list secret names; the agent types `{{NAME}}` and the value is
    /// filled in only when it reaches the browser. On machines without a
    /// keychain, set `TESTARENA_SECRET_<NAME>` instead.
    Secret {
        #[command(subcommand)]
        command: SecretCommand,
    },
    /// Check that the tools Test-Arena needs are installed.
    Doctor,
}

#[derive(clap::Args)]
struct RunArgs {
    plan: PathBuf,
    /// Show the browser windows.
    #[arg(long)]
    headed: bool,
    /// Override the plan's viewport: desktop, tablet, phone or WIDTHxHEIGHT.
    #[arg(long, value_parser = Viewport::parse)]
    viewport: Option<Viewport>,
    /// Run in these browsers instead of the plan's, e.g. `--browsers chromium,webkit`.
    #[arg(long, value_delimiter = ',')]
    browsers: Option<Vec<Engine>>,
    /// Play these built-in personas instead of the plan's, e.g.
    /// `--personas first-time-visitor,impatient` (also: error-prone,
    /// power-user). Every goal runs once per browser and persona.
    #[arg(long, value_delimiter = ',', value_parser = parse_persona)]
    personas: Option<Vec<testarena_core::Persona>>,
    /// Model to use instead of the plan's `model`, e.g. `ollama/qwen3:8b`.
    #[arg(long)]
    model: Option<String>,
    /// Folder for run evidence (screenshots); each run gets a timestamped sub-folder.
    #[arg(long, default_value = "test-arena-runs")]
    out: PathBuf,
    /// Path to the built sidecar entry point. By default `driver/dist/index.js`
    /// is looked up from the working directory and from this executable's folder
    /// (or set TESTARENA_DRIVER).
    #[arg(long)]
    driver: Option<PathBuf>,
    /// Node executable to run the sidecar with.
    #[arg(long, default_value = "node")]
    node: String,
    /// Record a video of each browser (`<engine>/video.webm`), whatever the plan says.
    #[arg(long)]
    video: bool,
    /// Record a Playwright trace of each browser (`<engine>/trace.zip`), whatever the plan says.
    #[arg(long)]
    trace: bool,
}

#[derive(Subcommand)]
enum SecretCommand {
    /// Store a secret. Prompts for the value (hidden), or reads one line from stdin.
    Set { name: String },
    /// Remove a secret.
    Delete { name: String },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();

    match Cli::parse().command {
        Command::Init { path } => init(&path),
        Command::Validate { plan } => {
            let plan = Plan::load(&plan).with_context(|| format!("loading {}", plan.display()))?;
            let personas = match plan.personas.len() {
                0 => String::new(),
                n => format!(" × {n} persona(s)"),
            };
            println!(
                "ok: \"{}\" — {} goal(s) in {} browser(s){personas}",
                plan.name,
                plan.goals.len(),
                plan.browsers.len()
            );
            Ok(())
        }
        Command::Run(args) => run(args).await,
        Command::Export {
            run,
            browser,
            persona,
            out,
        } => export(&run, browser, persona.as_deref(), out),
        Command::History { plan, out, limit } => list_history(plan.as_deref(), &out, limit),
        Command::Secret { command } => secret(command),
        Command::Doctor => doctor(),
    }
}

fn export(
    run: &Path,
    browser: Option<testarena_driver::Engine>,
    persona: Option<&str>,
    out: Option<PathBuf>,
) -> Result<()> {
    let (dir, report_path) = if run.is_dir() {
        (run.to_path_buf(), run.join("report.json"))
    } else {
        (
            run.parent().unwrap_or(Path::new(".")).to_path_buf(),
            run.to_path_buf(),
        )
    };
    let report = RunReport::read(&report_path)
        .with_context(|| format!("reading {}", report_path.display()))?;
    let lane = pick_lane(&report, browser, persona)?;
    let test =
        testarena_core::export::playwright_test(&report, &lane).map_err(anyhow::Error::msg)?;
    let out = out.unwrap_or_else(|| dir.join(format!("{lane}.spec.ts")));
    std::fs::write(&out, &test.code).with_context(|| format!("writing {}", out.display()))?;
    println!("wrote {}", out.display());
    if !test.env.is_empty() {
        println!(
            "set these environment variables before running it: {}",
            test.env.join(", ")
        );
    }
    if test.unresolved > 0 {
        println!(
            "{} step(s) need a locator written by hand (marked TODO)",
            test.unresolved
        );
    }
    Ok(())
}

fn list_history(plan: Option<&str>, out: &Path, limit: u32) -> Result<()> {
    let db = out.join(history::DB_FILE);
    if !db.is_file() {
        println!("no runs recorded in {} yet", out.display());
        return Ok(());
    }
    let rows = history::History::open(&db)?.list(plan, limit)?;
    if rows.is_empty() {
        println!("no matching runs");
    }
    for r in rows {
        let cost = r.cost_usd.map(|c| format!("  ${c:.2}")).unwrap_or_default();
        println!(
            "{}  {:<4}  {}{cost}  {}",
            r.started_at,
            if r.passed { "PASS" } else { "FAIL" },
            r.plan,
            Path::new(&r.run_dir).join("report.html").display()
        );
    }
    Ok(())
}

fn secret(command: SecretCommand) -> Result<()> {
    use testarena_core::keychain::{check_name, Keychain, Store};
    let store = Keychain;
    match command {
        SecretCommand::Set { name } => {
            check_name(&name)?;
            let value = secrets::read_value(&name)?;
            store.set(&name, &value)?;
            println!("saved {name} to the OS keychain");
        }
        SecretCommand::Delete { name } => {
            check_name(&name)?;
            if store.delete(&name)? {
                println!("deleted {name}");
            } else {
                println!("{name} was not set");
            }
        }
    }
    Ok(())
}

fn init(path: &Path) -> Result<()> {
    if path.exists() {
        bail!("{} already exists", path.display());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, EXAMPLE_PLAN)?;
    println!("wrote {}", path.display());
    Ok(())
}

fn parse_persona(id: &str) -> Result<testarena_core::Persona, String> {
    testarena_core::Persona::built_in(id).ok_or_else(|| {
        format!(
            "unknown persona `{id}`; built-in personas are {} (custom ones go in the plan file)",
            testarena_core::Persona::built_in_ids().join(", ")
        )
    })
}

/// The lane to export: those matching `--browser` and `--persona`, the first
/// that passed if any did, else the first match (whose error explains why).
fn pick_lane(
    report: &RunReport,
    browser: Option<testarena_driver::Engine>,
    persona: Option<&str>,
) -> Result<String> {
    let matching: Vec<&BrowserResult> = report
        .browsers
        .iter()
        .filter(|b| browser.is_none_or(|e| b.engine == e))
        .filter(|b| persona.is_none_or(|p| b.persona.as_ref().is_some_and(|bp| bp.id == p)))
        .collect();
    if let Some(b) = matching.iter().find(|b| b.passed()) {
        return Ok(b.lane_id());
    }
    match (matching.first(), browser.is_some() || persona.is_some()) {
        (Some(b), true) => Ok(b.lane_id()),
        (None, true) => anyhow::bail!("the run has no results for that browser and persona"),
        _ => anyhow::bail!(
            "no browser passed every goal in this run; only passing runs can be exported"
        ),
    }
}

/// Prints one line per finished goal to stderr while a run is going, so long
/// runs show signs of life; the summary table on stdout comes at the end.
fn progress_printer(goals: usize) -> ProgressSink {
    ProgressSink::new(move |event| {
        if let Some(line) = progress_line(&event, goals) {
            eprintln!("{line}");
        }
    })
}

fn progress_line(event: &Progress, goals: usize) -> Option<String> {
    // `chromium`, or `chromium-impatient` with personas.
    let lane = |engine: &Engine, persona: &Option<String>| match persona {
        Some(p) => format!("{engine}-{p}"),
        None => engine.to_string(),
    };
    match event {
        Progress::GoalFinished {
            engine,
            persona,
            goal_index,
            verdict,
            reason,
        } => Some(format!(
            "  {:<8} goal {}/{goals} {}: {reason}",
            lane(engine, persona),
            goal_index + 1,
            format!("{verdict:?}").to_uppercase()
        )),
        Progress::BrowserFinished {
            engine,
            persona,
            error: Some(e),
        } => Some(format!("  {:<8} error: {e}", lane(engine, persona))),
        _ => None,
    }
}

async fn run(args: RunArgs) -> Result<()> {
    let RunArgs {
        plan: plan_path,
        headed,
        viewport,
        browsers,
        personas,
        model: model_override,
        out,
        driver: script,
        node,
        video,
        trace,
    } = args;
    let (plan_path, out, node) = (plan_path.as_path(), out.as_path(), node.as_str());
    let model_override = model_override.as_deref();
    let mut plan =
        Plan::load(plan_path).with_context(|| format!("loading {}", plan_path.display()))?;
    if let Some(browsers) = browsers {
        plan = plan.with_browsers(browsers)?;
    }
    if let Some(personas) = personas {
        plan = plan.with_personas(personas)?;
    }
    let spec = model_override.or(plan.model.as_deref()).context(
        "the plan has no `model`; add one (e.g. `model: anthropic/claude-sonnet-5-5` or `model: ollama/qwen3:8b`) or pass --model",
    )?;
    let plan_dir = plan_path.parent().unwrap_or(Path::new(""));
    let spec = &testarena_ai::resolve_spec_paths(spec, plan_dir);
    let env = |k: &str| std::env::var(k).ok();
    let model = testarena_ai::provider_from_spec(spec, |k| {
        keychain::credential(k, env, &keychain::Keychain)
    })?;
    let model_name = &model.name().to_string();
    // Fail before launching anything when a cost cap cannot be checked.
    let cost_limit = plan.cost_limit(model_name).map_err(anyhow::Error::msg)?;
    let secrets = keychain::load(&plan.secrets, env, &keychain::Keychain)?;
    let script = match script {
        Some(path) if path.is_file() => path,
        Some(path) => bail!("sidecar not found at {}", path.display()),
        None => testarena_driver::locate_sidecar(&testarena_driver::default_sidecar_roots())
            .context(SIDECAR_MISSING)?,
    };
    let driver: Arc<dyn BrowserDriver> = Arc::new(SidecarDriver::spawn(node, &script)?);
    let started = std::time::SystemTime::now();
    let run_dir = rundir::create_run_dir(out, started)?;
    let opts = RunOptions {
        headless: !headed,
        viewport,
        artifacts: Some(run_dir.clone()),
        video,
        trace,
        progress: Some(progress_printer(plan.goals.len())),
    };
    if (trace || plan.evidence.trace) && !plan.secrets.is_empty() {
        eprintln!("warning: the trace records what was typed, so it will contain this plan's secret values; keep it private");
    }

    let engines: Vec<String> = plan.browsers.iter().map(|e| e.to_string()).collect();
    println!(
        "Running \"{}\" with {} on {} in {} at {}",
        plan.name,
        model_name,
        plan.base_url,
        engines.join(", "),
        viewport.unwrap_or(plan.viewport)
    );
    if !plan.personas.is_empty() {
        let names: Vec<&str> = plan.personas.iter().map(|p| p.name.as_str()).collect();
        println!(
            "Personas: {} (each browser runs them one after another)",
            names.join(", ")
        );
    }
    if let Some(line) = estimate_line(&plan, plan.price_for(model_name)) {
        println!("{line}");
    }
    let model: Arc<dyn testarena_ai::ModelProvider> = Arc::from(model);
    let results = run_plan(
        driver,
        model.clone(),
        Arc::new(plan.clone()),
        opts,
        Arc::new(secrets),
    )
    .await;
    print!("{}", summary(&plan, &results));

    let mut report = RunReport::new(
        &plan,
        model_name,
        rundir::iso8601(started),
        started.elapsed().map(|d| d.as_secs_f64()).unwrap_or(0.0),
        results,
    )
    .with_usage(model.usage(), plan.price_for(model_name));
    println!("\nModel use: {}", usage_line(report.usage, report.cost_usd));
    if let Some(limit) = cost_limit {
        if limit.reached(report.usage) {
            println!(
                "Stopped calling the model near the cost budget of ${:.2}.",
                limit.max_usd
            );
        }
    }
    if let Err(e) = history::compare_and_record(&out.join(history::DB_FILE), &mut report, &run_dir)
    {
        eprintln!("warning: {e}; this run is not in the history");
    }
    if let Some(changes) = &report.changes {
        let lines = history::describe(changes);
        if lines.is_empty() {
            println!(
                "No changes since the last run ({}).",
                changes.previous_started_at
            );
        } else {
            println!("\nSince the last run ({}):", changes.previous_started_at);
            for line in lines {
                println!("  {line}");
            }
        }
    }
    match report.write(&run_dir) {
        Ok(()) => println!("\nReport: {}", run_dir.join("report.html").display()),
        Err(e) => eprintln!("\ncould not write the report to {}: {e}", run_dir.display()),
    }
    let results = report.browsers;

    let failed = results.iter().filter(|r| !r.passed()).count();
    // With personas each browser runs several lanes.
    let what = if plan.personas.is_empty() {
        "browser(s)"
    } else {
        "browser/persona lane(s)"
    };
    if failed > 0 {
        bail!("{failed} of {} {what} did not pass", results.len());
    }
    println!("all goals passed in {} {what}", results.len());
    Ok(())
}

/// What the run may cost, said before it starts; `None` for free models.
fn estimate_line(plan: &Plan, price: Option<testarena_ai::Price>) -> Option<String> {
    let calls = plan.max_model_calls();
    let cap = plan
        .budget
        .max_cost_usd
        .map(|max| format!("; it stops at ${max:.2}"))
        .unwrap_or_else(|| "; set budget.max_cost_usd for a hard limit".into());
    match price.map(|p| plan.estimated_max_cost(p)) {
        Some(e) if e > 0.0 => Some(format!(
            "Up to {calls} model calls, about ${e:.2} if every step is used{cap}"
        )),
        Some(_) => None,
        None => Some(format!(
            "Up to {calls} model calls; cost unknown for this model{cap}"
        )),
    }
}

fn verdict_label(v: testarena_ai::Verdict) -> &'static str {
    match v {
        testarena_ai::Verdict::Pass => "PASS",
        testarena_ai::Verdict::Fail => "FAIL",
        testarena_ai::Verdict::Blocked => "BLOCKED",
    }
}

/// A goal-by-browser grid of verdicts, then the reasons for anything that
/// did not pass.
fn summary(plan: &Plan, results: &[BrowserResult]) -> String {
    use std::fmt::Write;
    const MAX_GOAL: usize = 50;
    let short = |g: &str| -> String {
        if g.chars().count() > MAX_GOAL {
            format!("{}…", g.chars().take(MAX_GOAL - 1).collect::<String>())
        } else {
            g.to_string()
        }
    };
    let goal_width = plan
        .goals
        .iter()
        .map(|g| short(g).chars().count())
        .max()
        .unwrap_or(0)
        .max("Steps".len());

    // One column per lane: `chromium`, or `chromium-impatient` with personas.
    let lanes: Vec<String> = results.iter().map(|r| r.lane_id()).collect();
    let col = lanes.iter().map(|l| l.len()).max().unwrap_or(0).max(9);
    let mut out = String::new();
    let _ = write!(out, "\n{:<goal_width$}", "Goal");
    for lane in &lanes {
        let _ = write!(out, "  {lane:<col$}");
    }
    out.push('\n');
    for (i, goal) in plan.goals.iter().enumerate() {
        let _ = write!(out, "{:<goal_width$}", short(goal));
        for r in results {
            let cell = match r.goals.get(i) {
                Some(g) => verdict_label(g.verdict),
                None => "ERROR",
            };
            let _ = write!(out, "  {cell:<col$}");
        }
        out.push('\n');
    }
    let _ = write!(out, "{:<goal_width$}", "Steps");
    for r in results {
        let _ = write!(out, "  {:<col$}", r.steps());
    }
    out.push('\n');

    let mut details = String::new();
    for (r, lane) in results.iter().zip(&lanes) {
        if let Some(e) = &r.error {
            let _ = writeln!(details, "  {lane} error: {e}");
        }
        let (a11y, findings): (Vec<_>, Vec<_>) = r
            .goals
            .iter()
            .flat_map(|g| &g.findings)
            .partition(|f| f.kind == testarena_core::FindingKind::Accessibility);
        if !a11y.is_empty() {
            let _ = writeln!(
                details,
                "  {lane} accessibility: {} problem(s), listed in the report",
                a11y.len()
            );
        }
        for f in findings {
            let severity = f
                .severity
                .map(|s| format!(" ({s:?})").to_lowercase())
                .unwrap_or_default();
            let _ = writeln!(details, "  {lane} finding{severity}: {}", f.message);
        }
        for g in r
            .goals
            .iter()
            .filter(|g| g.verdict != testarena_ai::Verdict::Pass)
        {
            let _ = writeln!(
                details,
                "  {lane} {} \"{}\": {}",
                verdict_label(g.verdict),
                g.goal,
                g.reason
            );
        }
    }
    if !details.is_empty() {
        out.push_str("\nDetails:\n");
        out.push_str(&details);
    }
    out.lines()
        .map(|l| l.trim_end().to_string() + "\n")
        .collect()
}

fn doctor() -> Result<()> {
    match std::process::Command::new("node").arg("--version").output() {
        Ok(out) if out.status.success() => {
            println!("node      {}", String::from_utf8_lossy(&out.stdout).trim());
        }
        _ => println!("node      MISSING — install Node.js 20 or newer"),
    }
    match testarena_driver::locate_sidecar(&testarena_driver::default_sidecar_roots()) {
        Some(path) if path.is_file() => println!("sidecar   {}", path.display()),
        Some(path) => println!("sidecar   MISSING at {} (TESTARENA_DRIVER)", path.display()),
        None => println!("sidecar   MISSING — {SIDECAR_MISSING}"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use testarena_ai::Verdict;
    use testarena_core::GoalResult;
    use testarena_driver::Engine;

    #[test]
    fn progress_lines_for_finished_goals_and_errors() {
        let done = Progress::GoalFinished {
            engine: Engine::Firefox,
            persona: None,
            goal_index: 1,
            verdict: Verdict::Fail,
            reason: "wrong total".into(),
        };
        assert_eq!(
            progress_line(&done, 3).unwrap(),
            "  firefox  goal 2/3 FAIL: wrong total"
        );
        let crashed = Progress::BrowserFinished {
            engine: Engine::Webkit,
            persona: None,
            error: Some("could not launch".into()),
        };
        assert_eq!(
            progress_line(&crashed, 3).unwrap(),
            "  webkit   error: could not launch"
        );
        let ok = Progress::BrowserFinished {
            engine: Engine::Webkit,
            persona: None,
            error: None,
        };
        assert!(progress_line(&ok, 3).is_none());
        let persona = Progress::GoalFinished {
            engine: Engine::Chromium,
            persona: Some("impatient".into()),
            goal_index: 0,
            verdict: Verdict::Pass,
            reason: "ok".into(),
        };
        assert_eq!(
            progress_line(&persona, 3).unwrap(),
            "  chromium-impatient goal 1/3 PASS: ok"
        );
    }

    fn lane(engine: Engine, persona: &str, verdict: Verdict) -> BrowserResult {
        BrowserResult {
            engine,
            persona: testarena_core::Persona::built_in(persona),
            viewport: Viewport::DESKTOP,
            video: None,
            trace: None,
            goals: vec![GoalResult::not_run("Pay", verdict, "r")],
            error: None,
        }
    }

    #[test]
    fn persona_lanes_get_their_own_columns_and_export_choice() {
        let plan = Plan::from_yaml(
            "name: t\nbase_url: http://x/\ngoals: [Pay]\npersonas: [impatient, power-user]",
        )
        .unwrap();
        let results = vec![
            lane(Engine::Chromium, "impatient", Verdict::Fail),
            lane(Engine::Chromium, "power-user", Verdict::Pass),
        ];
        let s = summary(&plan, &results);
        assert!(
            s.contains("Goal   chromium-impatient   chromium-power-user\nPay    FAIL                 PASS\nSteps  0                    0\n"),
            "{s}"
        );
        assert!(s.contains("chromium-impatient FAIL \"Pay\": r"), "{s}");

        let report = RunReport::new(&plan, "m", "t".into(), 1.0, results);
        assert_eq!(
            pick_lane(&report, None, None).unwrap(),
            "chromium-power-user"
        );
        assert_eq!(
            pick_lane(&report, None, Some("impatient")).unwrap(),
            "chromium-impatient"
        );
        assert!(pick_lane(&report, Some(Engine::Firefox), None).is_err());
    }

    #[test]
    fn summary_shows_grid_and_reasons() {
        let plan = Plan::from_yaml(
            "name: t\nbase_url: http://x/\nbrowsers: [chromium, firefox]\ngoals: [Log in, Check out]",
        )
        .unwrap();
        let results = vec![
            BrowserResult {
                engine: Engine::Chromium,
                persona: None,
                viewport: Viewport::DESKTOP,
                video: None,
                trace: None,
                goals: vec![
                    GoalResult::not_run("Log in", Verdict::Pass, "ok"),
                    GoalResult {
                        findings: vec![testarena_core::Finding {
                            kind: testarena_core::FindingKind::BlockedNavigation,
                            step: 2,
                            message: "navigation to https://ads.example/ blocked".into(),
                            severity: None,
                        }],
                        ..GoalResult::not_run("Check out", Verdict::Pass, "ok")
                    },
                ],
                error: None,
            },
            BrowserResult {
                engine: Engine::Firefox,
                persona: None,
                viewport: Viewport::DESKTOP,
                video: None,
                trace: None,
                goals: vec![
                    GoalResult::not_run("Log in", Verdict::Pass, "ok"),
                    GoalResult::not_run("Check out", Verdict::Fail, "button does nothing"),
                ],
                error: None,
            },
        ];
        let s = summary(&plan, &results);
        assert!(s.contains("Goal       chromium   firefox\n"), "{s}");
        assert!(s.contains("Check out  PASS       FAIL"), "{s}");
        assert!(
            s.contains("firefox FAIL \"Check out\": button does nothing"),
            "{s}"
        );
        assert!(!s.contains("chromium PASS"), "{s}");
        assert!(
            s.contains("chromium finding: navigation to https://ads.example/ blocked"),
            "{s}"
        );
    }

    #[test]
    fn summary_marks_missing_goals_as_errors() {
        let plan = Plan::from_yaml("name: t\nbase_url: http://x/\ngoals: [a]").unwrap();
        let results = vec![BrowserResult {
            engine: Engine::Chromium,
            persona: None,
            viewport: Viewport::DESKTOP,
            video: None,
            trace: None,
            goals: vec![],
            error: Some("could not launch chromium".into()),
        }];
        let s = summary(&plan, &results);
        assert!(s.contains("ERROR"), "{s}");
        assert!(
            s.contains("chromium error: could not launch chromium"),
            "{s}"
        );
    }

    #[test]
    fn estimate_lines() {
        let mut plan = Plan::from_yaml(
            "name: t\nbase_url: http://x/\nbudget: { max_steps: 10 }\ngoals: [g]\n",
        )
        .unwrap();
        let price = testarena_ai::Price {
            input_per_mtok: 2.0,
            output_per_mtok: 10.0,
        };
        assert_eq!(
            estimate_line(&plan, Some(price)).unwrap(),
            "Up to 10 model calls, about $0.40 if every step is used; set budget.max_cost_usd for a hard limit"
        );
        plan.budget.max_cost_usd = Some(0.25);
        assert!(estimate_line(&plan, Some(price))
            .unwrap()
            .ends_with("; it stops at $0.25"));
        assert_eq!(estimate_line(&plan, Some(testarena_ai::Price::FREE)), None);
        assert!(estimate_line(&plan, None).unwrap().contains("cost unknown"));
    }
}
