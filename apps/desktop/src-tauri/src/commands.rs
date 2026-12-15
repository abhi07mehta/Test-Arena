//! Commands the UI calls. They use the same core as the CLI.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;
use testarena_core::{keychain, run_plan as run_core, rundir, Plan, RunOptions, RunReport};
use testarena_driver::{BrowserDriver, SidecarDriver, Viewport};

/// What a finished run hands back to the UI.
#[derive(Serialize)]
pub struct RunOutcome {
    pub report: RunReport,
    /// `report.html` in the run folder.
    pub report_path: String,
}

#[tauri::command]
pub fn load_plan(path: String) -> Result<Plan, String> {
    Plan::load(Path::new(&path)).map_err(|e| e.to_string())
}

/// Run a plan in all its browsers and write the report next to the plan,
/// in `test-arena-runs/<timestamp>/`.
#[tauri::command]
pub async fn run_plan(path: String, headed: bool) -> Result<RunOutcome, String> {
    run(Path::new(&path), headed)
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
) -> Result<RunOutcome, Box<dyn std::error::Error + Send + Sync>> {
    let plan = Plan::load(plan_path)?;
    let spec = plan.model.clone().ok_or(
        "the plan has no `model`; add one, e.g. `model: anthropic/claude-sonnet-5-5` or `model: ollama/qwen3:8b`",
    )?;
    // Apps started from the desktop do not inherit a shell environment, so
    // API keys are also looked up in the keychain (`test-arena secret set`).
    let env = |k: &str| std::env::var(k).ok();
    let model = testarena_ai::provider_from_spec(&spec, |k| {
        keychain::credential(k, env, &keychain::Keychain)
    })?;
    let secrets = keychain::load(&plan.secrets, env, &keychain::Keychain)?;

    let plan_dir = plan_path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let script = locate_sidecar(&search_roots(plan_dir)).ok_or(
        "could not find the browser sidecar (driver/dist/index.js); build it with `cd driver && npm install && npm run build`, or set TESTARENA_DRIVER",
    )?;
    let node = std::env::var("TESTARENA_NODE").unwrap_or_else(|_| "node".into());
    let driver: Arc<dyn BrowserDriver> = Arc::new(SidecarDriver::spawn(&node, &script)?);

    let started = std::time::SystemTime::now();
    let run_dir = rundir::create_run_dir(&plan_dir.join("test-arena-runs"), started)?;
    let opts = RunOptions {
        headless: !headed,
        viewport: Viewport::DESKTOP,
        artifacts: Some(run_dir.clone()),
    };
    let model_name = model.name().to_string();
    let results = run_core(
        driver,
        Arc::from(model),
        Arc::new(plan.clone()),
        opts,
        Arc::new(secrets),
    )
    .await;
    let report = RunReport::new(
        &plan,
        &model_name,
        rundir::iso8601(started),
        started.elapsed().map(|d| d.as_secs_f64()).unwrap_or(0.0),
        results,
    );
    report.write(&run_dir)?;
    Ok(RunOutcome {
        report,
        report_path: run_dir.join("report.html").to_string_lossy().into_owned(),
    })
}

/// Where to look for the sidecar: the plan's folder, the working directory
/// and the app's own folder, each with all their parents.
fn search_roots(plan_dir: &Path) -> Vec<PathBuf> {
    let mut roots = vec![plan_dir.to_path_buf()];
    roots.extend(std::env::current_dir().ok());
    roots.extend(
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf)),
    );
    roots
}

/// `$TESTARENA_DRIVER` if set, else the first `driver/dist/index.js` found in
/// a root or any of its parents.
fn locate_sidecar(roots: &[PathBuf]) -> Option<PathBuf> {
    if let Ok(path) = std::env::var("TESTARENA_DRIVER") {
        return Some(PathBuf::from(path));
    }
    roots.iter().find_map(|root| {
        root.ancestors()
            .map(|dir| dir.join("driver").join("dist").join("index.js"))
            .find(|candidate| candidate.is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_sidecar_in_a_parent_folder() {
        let root = std::env::temp_dir().join(format!("testarena-desktop-{}", std::process::id()));
        let nested = root.join("project").join("tests");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(root.join("driver/dist")).unwrap();
        std::fs::write(root.join("driver/dist/index.js"), "").unwrap();
        assert_eq!(
            locate_sidecar(std::slice::from_ref(&nested)),
            Some(root.join("driver").join("dist").join("index.js"))
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn loads_the_example_plans() {
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/plans");
        for name in ["smoke.yaml", "checkout.yaml", "explore.yaml"] {
            let plan = load_plan(examples.join(name).to_string_lossy().into_owned()).unwrap();
            assert!(!plan.goals.is_empty(), "{name}");
        }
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
        let out = run_plan(plan.to_string_lossy().into_owned(), false)
            .await
            .unwrap();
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
