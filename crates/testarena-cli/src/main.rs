//! `test-arena` command-line interface.

mod secrets;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use testarena_core::{run_plan, BrowserResult, Plan, RunOptions, RunReport};
use testarena_driver::BrowserDriver;
use testarena_driver::{SidecarDriver, Viewport};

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
    Run {
        plan: PathBuf,
        /// Show the browser windows.
        #[arg(long)]
        headed: bool,
        /// Model to use instead of the plan's `model`, e.g. `ollama/qwen3:8b`.
        #[arg(long)]
        model: Option<String>,
        /// Folder for run evidence (screenshots); each run gets a timestamped sub-folder.
        #[arg(long, default_value = "test-arena-runs")]
        out: PathBuf,
        /// Path to the built sidecar entry point.
        #[arg(long, default_value = "driver/dist/index.js")]
        driver: PathBuf,
        /// Node executable to run the sidecar with.
        #[arg(long, default_value = "node")]
        node: String,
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
            println!(
                "ok: \"{}\" — {} goal(s) in {} browser(s)",
                plan.name,
                plan.goals.len(),
                plan.browsers.len()
            );
            Ok(())
        }
        Command::Run {
            plan,
            headed,
            model,
            out,
            driver,
            node,
        } => run(&plan, headed, model.as_deref(), &out, &driver, &node).await,
        Command::Secret { command } => secret(command),
        Command::Doctor => doctor(),
    }
}

fn secret(command: SecretCommand) -> Result<()> {
    use secrets::Store;
    let store = secrets::Keychain;
    match command {
        SecretCommand::Set { name } => {
            secrets::check_name(&name)?;
            let value = secrets::read_value(&name)?;
            store.set(&name, &value)?;
            println!("saved {name} to the OS keychain");
        }
        SecretCommand::Delete { name } => {
            secrets::check_name(&name)?;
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

async fn run(
    plan_path: &Path,
    headed: bool,
    model_override: Option<&str>,
    out: &Path,
    script: &Path,
    node: &str,
) -> Result<()> {
    let plan = Plan::load(plan_path).with_context(|| format!("loading {}", plan_path.display()))?;
    let spec = model_override.or(plan.model.as_deref()).context(
        "the plan has no `model`; add one (e.g. `model: anthropic/claude-sonnet-5-5` or `model: ollama/qwen3:8b`) or pass --model",
    )?;
    let model = testarena_ai::provider_from_spec(spec, |k| std::env::var(k).ok())?;
    let secrets = secrets::load(&plan.secrets, |k| std::env::var(k).ok(), &secrets::Keychain)?;
    if !script.exists() {
        bail!(
            "sidecar not found at {} — build it with `cd driver && npm install && npm run build`",
            script.display()
        );
    }
    let driver: Arc<dyn BrowserDriver> = Arc::new(SidecarDriver::spawn(node, script)?);
    let started = std::time::SystemTime::now();
    let run_dir = create_run_dir(out, started)?;
    let opts = RunOptions {
        headless: !headed,
        viewport: Viewport::DESKTOP,
        artifacts: Some(run_dir.clone()),
    };

    let model_name = &model.name().to_string();
    let engines: Vec<String> = plan.browsers.iter().map(|e| e.to_string()).collect();
    println!(
        "Running \"{}\" with {} on {} in {}",
        plan.name,
        model_name,
        plan.base_url,
        engines.join(", ")
    );
    let results = run_plan(
        driver,
        Arc::from(model),
        Arc::new(plan.clone()),
        opts,
        Arc::new(secrets),
    )
    .await;
    print!("{}", summary(&plan, &results));

    let report = RunReport::new(
        &plan,
        model_name,
        iso8601(started),
        started.elapsed().map(|d| d.as_secs_f64()).unwrap_or(0.0),
        results,
    );
    match report.write(&run_dir) {
        Ok(()) => println!("\nReport: {}", run_dir.join("report.html").display()),
        Err(e) => eprintln!("\ncould not write the report to {}: {e}", run_dir.display()),
    }
    let results = report.browsers;

    let failed = results.iter().filter(|r| !r.passed()).count();
    if failed > 0 {
        bail!("{failed} of {} browser(s) did not pass", results.len());
    }
    println!("all goals passed in {} browser(s)", results.len());
    Ok(())
}

/// `YYYYMMDD-HHMMSS` in UTC, for folder names.
fn timestamp(now: std::time::SystemTime) -> String {
    let (y, mo, d, h, mi, s) = utc(now);
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}")
}

/// `YYYY-MM-DDTHH:MM:SSZ`.
fn iso8601(now: std::time::SystemTime) -> String {
    let (y, mo, d, h, mi, s) = utc(now);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// UTC calendar fields: year, month, day, hour, minute, second.
fn utc(now: std::time::SystemTime) -> (i64, i64, i64, u64, u64, u64) {
    let secs = now
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day, rem / 3_600, rem % 3_600 / 60, rem % 60)
}

/// Create a fresh, absolute run folder under `out`.
fn create_run_dir(out: &Path, now: std::time::SystemTime) -> Result<PathBuf> {
    std::fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;
    let out = out.canonicalize()?;
    let stamp = timestamp(now);
    for n in 1.. {
        let dir = if n == 1 {
            out.join(&stamp)
        } else {
            out.join(format!("{stamp}-{n}"))
        };
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("creating {}", dir.display())),
        }
    }
    unreachable!()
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
        .max("Goal".len());

    let mut out = String::new();
    let _ = write!(out, "\n{:<goal_width$}", "Goal");
    for r in results {
        let _ = write!(out, "  {:<9}", r.engine);
    }
    out.push('\n');
    for (i, goal) in plan.goals.iter().enumerate() {
        let _ = write!(out, "{:<goal_width$}", short(goal));
        for r in results {
            let cell = match r.goals.get(i) {
                Some(g) => verdict_label(g.verdict),
                None => "ERROR",
            };
            let _ = write!(out, "  {cell:<9}");
        }
        out.push('\n');
    }
    let _ = write!(out, "{:<goal_width$}", "Steps");
    for r in results {
        let _ = write!(out, "  {:<9}", r.steps());
    }
    out.push('\n');

    let mut details = String::new();
    for r in results {
        if let Some(e) = &r.error {
            let _ = writeln!(details, "  {} error: {e}", r.engine);
        }
        for f in r.goals.iter().flat_map(|g| &g.findings) {
            let severity = f
                .severity
                .map(|s| format!(" ({s:?})").to_lowercase())
                .unwrap_or_default();
            let _ = writeln!(details, "  {} finding{severity}: {}", r.engine, f.message);
        }
        for g in r
            .goals
            .iter()
            .filter(|g| g.verdict != testarena_ai::Verdict::Pass)
        {
            let _ = writeln!(
                details,
                "  {} {} \"{}\": {}",
                r.engine,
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
    let built = Path::new("driver/dist/index.js").exists();
    println!(
        "sidecar   {}",
        if built {
            "built"
        } else {
            "not built — run `cd driver && npm install && npm run build`"
        }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use testarena_ai::Verdict;
    use testarena_core::GoalResult;
    use testarena_driver::Engine;

    #[test]
    fn summary_shows_grid_and_reasons() {
        let plan = Plan::from_yaml(
            "name: t\nbase_url: http://x/\nbrowsers: [chromium, firefox]\ngoals: [Log in, Check out]",
        )
        .unwrap();
        let results = vec![
            BrowserResult {
                engine: Engine::Chromium,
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
    fn timestamps_are_utc_and_sortable() {
        let at = |secs| std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
        assert_eq!(timestamp(at(0)), "19700101-000000");
        assert_eq!(timestamp(at(951_782_400)), "20000229-000000");
        assert_eq!(timestamp(at(1_797_340_335)), "20261215-131215");
        assert_eq!(iso8601(at(1_797_340_335)), "2026-12-15T13:12:15Z");
    }

    #[test]
    fn run_dirs_never_collide() {
        let out = std::env::temp_dir().join(format!("testarena-runs-{}", std::process::id()));
        let now = std::time::SystemTime::now();
        let a = create_run_dir(&out, now).unwrap();
        let b = create_run_dir(&out, now).unwrap();
        assert_ne!(a, b);
        assert!(a.is_absolute() && a.is_dir() && b.is_dir());
        assert!(b.to_string_lossy().ends_with("-2"));
        std::fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn summary_marks_missing_goals_as_errors() {
        let plan = Plan::from_yaml("name: t\nbase_url: http://x/\ngoals: [a]").unwrap();
        let results = vec![BrowserResult {
            engine: Engine::Chromium,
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
}
