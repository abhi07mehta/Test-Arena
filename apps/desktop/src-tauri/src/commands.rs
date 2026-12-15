//! Commands the UI calls. They use the same core as the CLI.

use serde::Serialize;
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;
use testarena_core::{
    history, keychain, run_plan as run_core, rundir, Plan, RunOptions, RunReport,
};
use testarena_driver::{BrowserDriver, SidecarDriver};

/// What a finished run hands back to the UI.
#[derive(Serialize)]
pub struct RunOutcome {
    pub report: RunReport,
    /// `report.html` in the run folder.
    pub report_path: String,
}

/// A plan as the UI shows it, with the cost estimate worked out.
#[derive(serde::Serialize)]
pub struct PlanInfo {
    #[serde(flatten)]
    pub plan: Plan,
    pub max_model_calls: u64,
    /// Rough estimate in US dollars if every step is used; `None` when the
    /// model has no known price.
    pub estimated_max_cost_usd: Option<f64>,
}

#[tauri::command]
pub fn load_plan(path: String) -> Result<PlanInfo, String> {
    let plan = Plan::load(Path::new(&path)).map_err(|e| e.to_string())?;
    let estimate = plan
        .model
        .as_deref()
        .and_then(|m| plan.price_for(m))
        .map(|p| plan.estimated_max_cost(p));
    Ok(PlanInfo {
        max_model_calls: plan.max_model_calls(),
        estimated_max_cost_usd: estimate,
        plan,
    })
}

/// Run a plan in all its browsers and write the report next to the plan,
/// in `test-arena-runs/<timestamp>/`.
#[tauri::command]
pub async fn run_plan(app: AppHandle, path: String, headed: bool) -> Result<RunOutcome, String> {
    // Installers bundle the sidecar as a resource (tauri.bundle.conf.json).
    let resources = app.path().resource_dir().ok();
    run(Path::new(&path), headed, resources)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_report(app: AppHandle, path: String) -> Result<(), String> {
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| e.to_string())
}

async fn run(
    plan_path: &Path,
    headed: bool,
    resource_dir: Option<std::path::PathBuf>,
) -> Result<RunOutcome, Box<dyn std::error::Error + Send + Sync>> {
    let plan = Plan::load(plan_path)?;
    let spec = plan.model.clone().ok_or(
        "the plan has no `model`; add one, e.g. `model: anthropic/claude-sonnet-5-5` or `model: ollama/qwen3:8b`",
    )?;
    // Apps started from the desktop do not inherit a shell environment, so
    // API keys are also looked up in the keychain (`test-arena secret set`).
    let env = |k: &str| std::env::var(k).ok();
    let plan_dir = plan_path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let spec = testarena_ai::resolve_spec_paths(&spec, plan_dir);
    let model = testarena_ai::provider_from_spec(&spec, |k| {
        keychain::credential(k, env, &keychain::Keychain)
    })?;
    let secrets = keychain::load(&plan.secrets, env, &keychain::Keychain)?;

    let mut roots = vec![plan_dir.to_path_buf()];
    roots.extend(resource_dir);
    roots.extend(testarena_driver::default_sidecar_roots());
    let script = testarena_driver::locate_sidecar(&roots).ok_or(
        "could not find the browser sidecar (driver/dist/index.js); build it with `cd driver && npm install && npm run build`, or set TESTARENA_DRIVER",
    )?;
    let node = std::env::var("TESTARENA_NODE").unwrap_or_else(|_| "node".into());
    // Refuse a cost cap that cannot be checked before starting anything.
    plan.cost_limit(model.name())?;
    let driver: Arc<dyn BrowserDriver> = Arc::new(SidecarDriver::spawn(&node, &script)?);

    let started = std::time::SystemTime::now();
    let run_dir = rundir::create_run_dir(&plan_dir.join("test-arena-runs"), started)?;
    let opts = RunOptions {
        headless: !headed,
        viewport: None,
        artifacts: Some(run_dir.clone()),
        video: false,
        trace: false,
    };
    let model_name = model.name().to_string();
    let model: Arc<dyn testarena_ai::ModelProvider> = Arc::from(model);
    let results = run_core(
        driver,
        model.clone(),
        Arc::new(plan.clone()),
        opts,
        Arc::new(secrets),
    )
    .await;
    let mut report = RunReport::new(
        &plan,
        &model_name,
        rundir::iso8601(started),
        started.elapsed().map(|d| d.as_secs_f64()).unwrap_or(0.0),
        results,
    )
    .with_usage(model.usage(), plan.price_for(&model_name));
    let db = plan_dir.join("test-arena-runs").join(history::DB_FILE);
    if let Err(e) = history::compare_and_record(&db, &mut report, &run_dir) {
        eprintln!("warning: {e}; this run is not in the history");
    }
    report.write(&run_dir)?;
    Ok(RunOutcome {
        report,
        report_path: run_dir.join("report.html").to_string_lossy().into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_the_example_plans() {
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/plans");
        for name in ["smoke.yaml", "checkout.yaml", "explore.yaml"] {
            let plan = load_plan(examples.join(name).to_string_lossy().into_owned()).unwrap();
            assert!(!plan.plan.goals.is_empty(), "{name}");
            assert!(plan.max_model_calls > 0, "{name}");
        }
        // checkout.yaml uses a priced Anthropic model.
        let checkout = load_plan(
            examples
                .join("checkout.yaml")
                .to_string_lossy()
                .into_owned(),
        )
        .unwrap();
        assert!(checkout.estimated_max_cost_usd.is_some_and(|c| c > 0.0));
        assert!(load_plan("/no/such/plan.yaml".into()).is_err());
    }

    /// Runs a real plan end to end. Needs the demo shop on :3000, a built
    /// sidecar and Chromium: `cargo test -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn runs_a_plan_and_writes_the_report() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .canonicalize()
            .unwrap();
        let dir =
            std::env::temp_dir().join(format!("testarena-desktop-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let plan = dir.join("plan.yaml");
        std::fs::write(
            &plan,
            format!(
                "name: desktop\nbase_url: http://localhost:3000\nmodel: scripted/{}\nsecrets: [DEMO_PASSWORD]\ngoals: [Search for mug, Follow the blog link in the footer]\n",
                repo.join("demo-app/plans/e2e.script.json").display()
            ),
        )
        .unwrap();
        std::env::set_var("TESTARENA_SECRET_DEMO_PASSWORD", "correct-horse");
        let out = run(&plan, false, None).await.unwrap();
        assert!(Path::new(&out.report_path).is_file());
        let verdicts: Vec<_> = out.report.browsers[0]
            .goals
            .iter()
            .map(|g| g.verdict)
            .collect();
        assert_eq!(verdicts.len(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
