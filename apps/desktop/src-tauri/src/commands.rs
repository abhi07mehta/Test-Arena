//! Commands the UI calls. They use the same core as the CLI.
//!
//! The UI is trusted (it is bundled and the CSP only allows the app's own
//! origin), but the paths it passes back can come from files on disk (a
//! plan folder's `history.db`, which a cloned repository could ship). So every
//! command that takes a run folder checks that it really is one: a
//! timestamp-named folder directly inside `test-arena-runs`, symlinks
//! resolved. Screenshots must resolve inside it, and only a run folder or its
//! `report.html` is ever handed to the OS to open.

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

#[tauri::command(async)]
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
#[tauri::command(async)]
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
#[tauri::command(async)]
pub fn load_run(run_dir: String) -> Result<RunOutcome, String> {
    let dir = run_folder(Path::new(&run_dir))?;
    let report = RunReport::read(&dir.join("report.json"))
        .map_err(|e| format!("cannot read the report in {run_dir}: {e}"))?;
    Ok(RunOutcome {
        report,
        report_path: shown(&dir.join("report.html")),
        run_dir: shown(&dir),
    })
}

/// A screenshot from a run folder as a `data:` URL.
#[tauri::command(async)]
pub fn read_screenshot(run_dir: String, file: String) -> Result<String, String> {
    let path = evidence_path(&run_folder(Path::new(&run_dir))?, &file)?;
    let bytes = std::fs::read(&path).map_err(|e| format!("cannot read {file}: {e}"))?;
    Ok(format!("data:image/png;base64,{}", base64(&bytes)))
}

/// Open a run's `report.html` in the default browser, or a run folder in
/// the file manager.
#[tauri::command(async)]
pub fn open_report(app: AppHandle, path: String) -> Result<(), String> {
    let target = openable(Path::new(&path))?;
    app.opener()
        .open_path(shown(&target), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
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

/// The canonical run folder, if `dir` is one: `<plan dir>/test-arena-runs/<timestamp>`
/// with a `report.json`. Folder names are `YYYYMMDD-HHMMSS` with an optional `-N`,
/// so an application bundle or any other folder that merely holds a
/// `report.json` is refused.
fn run_folder(dir: &Path) -> Result<PathBuf, String> {
    let not_run = || format!("{} is not a Test-Arena run folder", dir.display());
    let dir = dir.canonicalize().map_err(|_| not_run())?;
    let name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(not_run)?;
    let parent = dir
        .parent()
        .and_then(|p| p.file_name())
        .ok_or_else(not_run)?;
    let stamp = name.len() >= 15
        && name.chars().all(|c| c.is_ascii_digit() || c == '-')
        && name.as_bytes()[8] == b'-';
    if !stamp || parent != "test-arena-runs" || !dir.join("report.json").is_file() {
        return Err(not_run());
    }
    Ok(dir)
}

/// A canonical path as people (and the OS opener) expect it: Windows'
/// `\\?\C:\...` verbatim prefix removed. Comparisons use the canonical form.
fn shown(path: &Path) -> String {
    let s = path.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => rest.to_string(),
        Some(rest) => format!(r"\\{}", &rest[4..]),
        None => s.into_owned(),
    }
}

/// What `open_report` may hand to the OS: a run folder, or the `report.html`
/// directly inside one.
fn openable(path: &Path) -> Result<PathBuf, String> {
    if path.file_name().is_some_and(|f| f == "report.html") {
        let parent = path.parent().ok_or("report.html has no folder")?;
        let report = run_folder(parent)?.join("report.html");
        if report.is_file() {
            return Ok(report);
        }
        return Err(format!("{} does not exist", report.display()));
    }
    run_folder(path)
}

/// `file` inside `run_dir`, if it is a plain relative path to an image that
/// resolves (symlinks included) inside the run folder.
fn evidence_path(run_dir: &Path, file: &str) -> Result<PathBuf, String> {
    let rel = Path::new(file);
    let plain = rel.components().all(|c| matches!(c, Component::Normal(_)));
    let image = rel
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    let outside = || format!("{file} is not a screenshot in the run folder");
    if !plain || !image {
        return Err(outside());
    }
    let path = run_dir.join(rel).canonicalize().map_err(|_| outside())?;
    if !path.starts_with(run_dir) {
        return Err(outside());
    }
    Ok(path)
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
    // History and report.html read and encode files: keep them off the async workers.
    let report = {
        let (db, run_dir) = (runs.join(history::DB_FILE), run_dir.clone());
        tauri::async_runtime::spawn_blocking(move || -> std::io::Result<RunReport> {
            if let Err(e) = history::compare_and_record(&db, &mut report, &run_dir) {
                eprintln!("warning: {e}; this run is not in the history");
            }
            report.write(&run_dir)?;
            Ok(report)
        })
        .await??
    };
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
        for name in [
            "smoke.yaml",
            "checkout.yaml",
            "explore.yaml",
            "personas.yaml",
        ] {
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

    /// `<tmp>/plan/test-arena-runs/20260101-000000/` with a report and one screenshot.
    fn fake_run(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("ta-desktop-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let run = root.join("plan/test-arena-runs/20260101-000000");
        std::fs::create_dir_all(run.join("chromium")).unwrap();
        std::fs::write(run.join("report.json"), "{}").unwrap();
        std::fs::write(run.join("report.html"), "<!doctype html>").unwrap();
        std::fs::write(run.join("chromium/g01-s02.png"), [0u8; 4]).unwrap();
        (root, run.canonicalize().unwrap())
    }

    #[test]
    fn screenshots_must_stay_in_the_run_folder() {
        let (root, dir) = fake_run("shots");
        std::fs::write(root.join("outside.png"), [0u8; 4]).unwrap();
        assert_eq!(
            evidence_path(&dir, "chromium/g01-s02.png").unwrap(),
            dir.join("chromium/g01-s02.png")
        );
        for bad in [
            "../other/x.png",
            "/etc/passwd",
            "chromium/../../x.png",
            "chromium/trace.zip",
            "report.json",
            "chromium/missing.png",
        ] {
            assert!(evidence_path(&dir, bad).is_err(), "{bad}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("outside.png"), dir.join("chromium/link.png"))
                .unwrap();
            assert!(evidence_path(&dir, "chromium/link.png").is_err());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn shown_paths_drop_the_windows_verbatim_prefix() {
        assert_eq!(shown(Path::new(r"\\?\C:\runs\x")), r"C:\runs\x");
        assert_eq!(
            shown(Path::new(r"\\?\UNC\server\share\x")),
            r"\\server\share\x"
        );
        assert_eq!(shown(Path::new("/home/a/runs")), "/home/a/runs");
    }

    #[test]
    fn only_real_run_folders_are_accepted() {
        let (root, dir) = fake_run("folders");
        assert_eq!(run_folder(&dir).unwrap(), dir);
        // A folder that merely holds a report.json, e.g. an app bundle in a cloned repo.
        let bundle = root.join("plan/test-arena-runs/Evil.app");
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::write(bundle.join("report.json"), "{}").unwrap();
        let stray = root.join("plan/20260101-000000");
        std::fs::create_dir_all(&stray).unwrap();
        std::fs::write(stray.join("report.json"), "{}").unwrap();
        for bad in [bundle.clone(), stray, root.join("plan"), PathBuf::from("/")] {
            assert!(run_folder(&bad).is_err(), "{}", bad.display());
            assert!(
                read_screenshot(bad.to_string_lossy().into(), "chromium/g01-s02.png".into())
                    .is_err()
            );
            assert!(load_run(bad.to_string_lossy().into()).is_err());
        }
        assert_eq!(openable(&dir).unwrap(), dir);
        assert_eq!(
            openable(&dir.join("report.html")).unwrap(),
            dir.join("report.html")
        );
        assert!(openable(&bundle).is_err());
        assert!(openable(&bundle.join("report.html")).is_err());
        assert!(openable(&dir.join("report.json")).is_err());
        std::fs::remove_dir_all(&root).unwrap();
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
