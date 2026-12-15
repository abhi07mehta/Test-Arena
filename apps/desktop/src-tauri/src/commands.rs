//! Commands the UI calls. They use the same core as the CLI.
//!
//! The UI is trusted (it is bundled and the CSP only allows the app's own
//! origin), but commands still check their inputs: paths opened with the OS
//! must be a run's `report.html` or a run folder, and screenshots are read
//! only from inside a run folder.

use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;
use testarena_core::{
    history, keychain, run_plan as run_core, rundir, Plan, Progress, ProgressSink, RunOptions,
    RunReport,
};
use testarena_driver::{BrowserDriver, Engine, SidecarDriver, Viewport};

/// Event with a [`Progress`] payload, sent while a run is going.
pub const PROGRESS_EVENT: &str = "run-progress";
/// Event sent once the run folder exists, before any browser starts.
pub const STARTED_EVENT: &str = "run-started";

/// What a finished (or reopened) run hands back to the UI.
#[derive(Serialize)]
pub struct RunOutcome {
    pub report: RunReport,
    /// The run folder; screenshots are relative to it.
    pub run_dir: String,
    /// `report.html` in the run folder.
    pub report_path: String,
}

/// A plan as the UI shows it, with the cost estimate worked out.
#[derive(Serialize)]
pub struct PlanInfo {
    #[serde(flatten)]
    pub plan: Plan,
    pub max_model_calls: u64,
    /// Rough estimate in US dollars if every step is used; `None` when the
    /// model has no known price.
    pub estimated_max_cost_usd: Option<f64>,
}

/// Run settings chosen in the app; every field overrides the plan's.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct RunRequest {
    pub headed: bool,
    pub browsers: Option<Vec<Engine>>,
    /// `desktop`, `tablet`, `phone` or `WIDTHxHEIGHT`.
    pub viewport: Option<String>,
    pub video: bool,
    pub trace: bool,
}

#[derive(Clone, Serialize)]
struct RunStarted {
    run_dir: String,
    browsers: Vec<Engine>,
    goals: Vec<String>,
}

/// What the app needs to know about this machine.
#[derive(Serialize)]
pub struct AppInfo {
    pub version: String,
    /// `node --version`, or `None` when Node.js is not found.
    pub node: Option<String>,
    /// Where the browser sidecar is, or `None` when it is not found.
    pub sidecar: Option<String>,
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

/// Run a plan and write the report next to the plan, in
/// `test-arena-runs/<timestamp>/`. Sends [`STARTED_EVENT`] and then
/// [`PROGRESS_EVENT`]s while it runs.
#[tauri::command]
pub async fn run_plan(
    app: AppHandle,
    path: String,
    options: Option<RunRequest>,
) -> Result<RunOutcome, String> {
    // Installers bundle the sidecar as a resource (tauri.bundle.conf.json).
    let resources = app.path().resource_dir().ok();
    let progress = {
        let app = app.clone();
        ProgressSink::new(move |event: Progress| {
            let _ = app.emit(PROGRESS_EVENT, event);
        })
    };
    let started = {
        let app = app.clone();
        move |s: RunStarted| {
            let _ = app.emit(STARTED_EVENT, s);
        }
    };
    run(
        Path::new(&path),
        options.unwrap_or_default(),
        resources,
        Some(progress),
        started,
    )
    .await
    .map_err(|e| e.to_string())
}

/// Recent runs of a plan, newest first, from the history next to it.
#[tauri::command]
pub fn list_runs(path: String, limit: Option<u32>) -> Result<Vec<history::RunRow>, String> {
    let plan_path = Path::new(&path);
    let db = runs_dir(plan_path).join(history::DB_FILE);
    if !db.is_file() {
        return Ok(Vec::new());
    }
    let name = Plan::load(plan_path).ok().map(|p| p.name);
    history::History::open(&db)
        .and_then(|h| h.list(name.as_deref(), limit.unwrap_or(50).min(500)))
        .map_err(|e| e.to_string())
}

/// Reopen a finished run from its `report.json`.
#[tauri::command]
pub fn load_run(run_dir: String) -> Result<RunOutcome, String> {
    let dir = PathBuf::from(&run_dir);
    let report = RunReport::read(&dir.join("report.json"))
        .map_err(|e| format!("cannot read the report in {run_dir}: {e}"))?;
    Ok(RunOutcome {
        report,
        report_path: dir.join("report.html").to_string_lossy().into_owned(),
        run_dir,
    })
}

/// A screenshot from a run folder as a `data:` URL.
#[tauri::command]
pub fn read_screenshot(run_dir: String, file: String) -> Result<String, String> {
    let path = evidence_path(Path::new(&run_dir), &file)?;
    let bytes = std::fs::read(&path).map_err(|e| format!("cannot read {file}: {e}"))?;
    Ok(format!("data:image/png;base64,{}", base64(&bytes)))
}

/// Open a run's `report.html` in the default browser, or a run folder in
/// the file manager.
#[tauri::command]
pub fn open_report(app: AppHandle, path: String) -> Result<(), String> {
    let p = Path::new(&path);
    let allowed = p.is_dir() && p.join("report.json").is_file()
        || p.file_name().is_some_and(|f| f == "report.html") && p.is_file();
    if !allowed {
        return Err(format!(
            "{path} is not a run folder or a report.html, so it is not opened"
        ));
    }
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn app_info(app: AppHandle) -> AppInfo {
    let mut roots: Vec<PathBuf> = app.path().resource_dir().ok().into_iter().collect();
    roots.extend(testarena_driver::default_sidecar_roots());
    let node = std::process::Command::new(node_command())
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    AppInfo {
        version: app.package_info().version.to_string(),
        node,
        sidecar: testarena_driver::locate_sidecar(&roots).map(|p| p.to_string_lossy().into_owned()),
    }
}

fn node_command() -> String {
    std::env::var("TESTARENA_NODE").unwrap_or_else(|_| "node".into())
}

fn plan_dir(plan_path: &Path) -> &Path {
    plan_path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn runs_dir(plan_path: &Path) -> PathBuf {
    plan_dir(plan_path).join("test-arena-runs")
}

/// `file` inside `run_dir`, if it is a plain relative path to an image.
fn evidence_path(run_dir: &Path, file: &str) -> Result<PathBuf, String> {
    let rel = Path::new(file);
    let plain = rel.components().all(|c| matches!(c, Component::Normal(_)));
    let image = rel
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if !plain || !image {
        return Err(format!("{file} is not a screenshot in the run folder"));
    }
    Ok(run_dir.join(rel))
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

async fn run(
    plan_path: &Path,
    req: RunRequest,
    resource_dir: Option<PathBuf>,
    progress: Option<ProgressSink>,
    on_started: impl FnOnce(RunStarted),
) -> Result<RunOutcome, Box<dyn std::error::Error + Send + Sync>> {
    let mut plan = Plan::load(plan_path)?;
    if let Some(browsers) = req.browsers {
        plan = plan.with_browsers(browsers)?;
    }
    let viewport = req.viewport.as_deref().map(Viewport::parse).transpose()?;
    let spec = plan.model.clone().ok_or(
        "the plan has no `model`; add one, e.g. `model: anthropic/claude-sonnet-5-5` or `model: ollama/qwen3:8b`",
    )?;
    // Apps started from the desktop do not inherit a shell environment, so
    // API keys are also looked up in the keychain (`test-arena secret set`).
    let env = |k: &str| std::env::var(k).ok();
    let plan_dir = plan_dir(plan_path);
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
    // Refuse a cost cap that cannot be checked before starting anything.
    plan.cost_limit(model.name())?;
    let driver: Arc<dyn BrowserDriver> = Arc::new(SidecarDriver::spawn(&node_command(), &script)?);

    let started = std::time::SystemTime::now();
    let runs = runs_dir(plan_path);
    let run_dir = rundir::create_run_dir(&runs, started)?;
    on_started(RunStarted {
        run_dir: run_dir.to_string_lossy().into_owned(),
        browsers: plan.browsers.clone(),
        goals: plan.goals.clone(),
    });
    let opts = RunOptions {
        headless: !req.headed,
        viewport,
        artifacts: Some(run_dir.clone()),
        video: req.video,
        trace: req.trace,
        progress,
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
    let db = runs.join(history::DB_FILE);
    if let Err(e) = history::compare_and_record(&db, &mut report, &run_dir) {
        eprintln!("warning: {e}; this run is not in the history");
    }
    report.write(&run_dir)?;
    Ok(RunOutcome {
        report,
        report_path: run_dir.join("report.html").to_string_lossy().into_owned(),
        run_dir: run_dir.to_string_lossy().into_owned(),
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

    #[test]
    fn screenshots_must_stay_in_the_run_folder() {
        let dir = Path::new("/runs/20260101-000000");
        assert_eq!(
            evidence_path(dir, "chromium/g01-s02.png").unwrap(),
            dir.join("chromium/g01-s02.png")
        );
        for bad in [
            "../other/x.png",
            "/etc/passwd",
            "chromium/../../x.png",
            "chromium/trace.zip",
            "report.json",
        ] {
            assert!(evidence_path(dir, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn base64_matches_rfc4648() {
        for (raw, enc) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(raw.as_bytes()), enc);
        }
    }

    #[test]
    fn run_requests_default_to_the_plan() {
        let req: RunRequest = serde_json::from_str("{}").unwrap();
        assert!(!req.headed && req.browsers.is_none() && req.viewport.is_none());
        let req: RunRequest =
            serde_json::from_str(r#"{"browsers":["webkit"],"viewport":"phone","video":true}"#)
                .unwrap();
        assert_eq!(req.browsers, Some(vec![Engine::Webkit]));
        assert!(req.video);
    }

    #[test]
    fn history_is_empty_without_runs() {
        let dir = std::env::temp_dir().join(format!("ta-desktop-hist-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let plan = dir.join("plan.yaml");
        std::fs::write(&plan, "name: t\nbase_url: http://localhost/\ngoals: [x]\n").unwrap();
        assert!(list_runs(plan.to_string_lossy().into_owned(), None)
            .unwrap()
            .is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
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
        let events = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = {
            let events = events.clone();
            ProgressSink::new(move |e| events.lock().unwrap().push(e))
        };
        let mut started = None;
        let out = run(&plan, RunRequest::default(), None, Some(sink), |s| {
            started = Some(s.run_dir)
        })
        .await
        .unwrap();
        assert_eq!(started.as_deref(), Some(out.run_dir.as_str()));
        assert!(Path::new(&out.report_path).is_file());
        assert!(!events.lock().unwrap().is_empty());
        let runs = list_runs(plan.to_string_lossy().into_owned(), None).unwrap();
        assert_eq!(runs.len(), 1);
        let again = load_run(out.run_dir.clone()).unwrap();
        assert_eq!(again.report.goals, out.report.goals);
        let shot = again.report.browsers[0].goals[0].steps[0]
            .screenshot
            .clone()
            .unwrap();
        assert!(read_screenshot(out.run_dir, shot)
            .unwrap()
            .starts_with("data:image/png;base64,"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
