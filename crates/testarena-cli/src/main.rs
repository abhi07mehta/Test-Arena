//! `test-arena` command-line interface.

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use testarena_core::Plan;
use testarena_driver::{BrowserDriver, LaunchOptions, SidecarDriver, Viewport};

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
    /// Open the plan's base URL in each browser and report what loaded.
    ///
    /// Phase 0 smoke run: the AI agent loop is wired in Phase 1.
    Run {
        plan: PathBuf,
        /// Show the browser windows.
        #[arg(long)]
        headed: bool,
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
            driver,
            node,
        } => run(&plan, headed, &driver, &node).await,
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

async fn run(plan_path: &Path, headed: bool, script: &Path, node: &str) -> Result<()> {
    let plan = Plan::load(plan_path).with_context(|| format!("loading {}", plan_path.display()))?;
    if !script.exists() {
        bail!(
            "sidecar not found at {} — build it with `cd driver && npm install && npm run build`",
            script.display()
        );
    }
    let driver = SidecarDriver::spawn(node, script)?;
    let mut failures = 0;

    for engine in &plan.browsers {
        let session = driver
            .launch(LaunchOptions {
                engine: *engine,
                headless: !headed,
                viewport: Viewport::DESKTOP,
            })
            .await
            .with_context(|| format!("launching {engine}"))?;
        let result: Result<_, testarena_driver::DriverError> = async {
            driver.goto(&session, &plan.base_url).await?;
            driver.observe(&session).await
        }
        .await;
        driver.close(&session).await.ok();

        match result {
            Ok(obs) => {
                println!("{engine:<9} loaded \"{}\" ({})", obs.title, obs.url);
                for event in &obs.events {
                    println!("          {}: {}", event.kind, event.message);
                }
            }
            Err(e) => {
                failures += 1;
                println!("{engine:<9} FAILED: {e}");
            }
        }
    }

    if failures > 0 {
        bail!("{failures} browser(s) failed");
    }
    Ok(())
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
