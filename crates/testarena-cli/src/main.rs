//! `test-arena` command-line interface.

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use testarena_core::{run_browser, BrowserResult, Plan, RunOptions};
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
        /// Path to the built sidecar entry point.
        #[arg(long, default_value = "driver/dist/index.js")]
        driver: PathBuf,
        /// Node executable to run the sidecar with.
        #[arg(long, default_value = "node")]
        node: String,
    },
    /// Check that the tools Test-Arena needs are installed.
    Doctor,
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
            driver,
            node,
        } => run(&plan, headed, model.as_deref(), &driver, &node).await,
        Command::Doctor => doctor(),
    }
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
    script: &Path,
    node: &str,
) -> Result<()> {
    let plan = Plan::load(plan_path).with_context(|| format!("loading {}", plan_path.display()))?;
    let spec = model_override.or(plan.model.as_deref()).context(
        "the plan has no `model`; add one (e.g. `model: anthropic/claude-sonnet-5-5` or `model: ollama/qwen3:8b`) or pass --model",
    )?;
    let model = testarena_ai::provider_from_spec(spec, |k| std::env::var(k).ok())?;
    if !script.exists() {
        bail!(
            "sidecar not found at {} — build it with `cd driver && npm install && npm run build`",
            script.display()
        );
    }
    let driver = SidecarDriver::spawn(node, script)?;
    let opts = RunOptions {
        headless: !headed,
        viewport: Viewport::DESKTOP,
    };

    println!(
        "Running \"{}\" with {} on {}",
        plan.name,
        model.name(),
        plan.base_url
    );
    let mut results = Vec::new();
    for engine in &plan.browsers {
        let result = run_browser(&driver, model.as_ref(), &plan, *engine, opts).await;
        print_browser(&result);
        results.push(result);
    }

    let failed = results.iter().filter(|r| !r.passed()).count();
    if failed > 0 {
        bail!("{failed} of {} browser(s) did not pass", results.len());
    }
    println!("all goals passed in {} browser(s)", results.len());
    Ok(())
}

fn print_browser(r: &BrowserResult) {
    println!("\n{} ({} step(s))", r.engine, r.steps());
    for g in &r.goals {
        let verdict = format!("{:?}", g.verdict).to_uppercase();
        println!("  {verdict:<7} {}", g.goal);
        println!("          {}", g.reason);
    }
    if let Some(e) = &r.error {
        println!("  ERROR   {e}");
    }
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
