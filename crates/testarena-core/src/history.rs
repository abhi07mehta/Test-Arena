//! Run history in a local SQLite file, and what changed since the last run
//! of the same plan.
//!
//! The database lives next to the run folders (`test-arena-runs/history.db`),
//! so history stays with the project and is as private as the runs are.

use crate::agent::FindingKind;
use crate::report::RunReport;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;
use testarena_ai::Verdict;
use testarena_driver::Engine;

/// Schema version, kept in SQLite's `user_version`.
const SCHEMA_VERSION: i64 = 1;

#[derive(Debug, thiserror::Error)]
pub enum HistoryError {
    #[error("run history database: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("run history: stored report is unreadable: {0}")]
    Json(#[from] serde_json::Error),
    #[error("run history database was written by a newer Test-Arena (schema {0})")]
    NewerSchema(i64),
}

/// One stored run, without its full report.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunRow {
    pub id: i64,
    pub plan: String,
    pub base_url: String,
    pub started_at: String,
    pub passed: bool,
    pub model: String,
    pub cost_usd: Option<f64>,
    /// The run folder, as given when the run was recorded.
    pub run_dir: String,
}

/// What changed in a run compared with the previous run of the same plan.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Changes {
    pub previous_started_at: String,
    pub previous_run_dir: String,
    /// Goals whose verdict differs, per browser. `before` is `None` when the
    /// goal or browser was not in the previous run.
    pub verdicts: Vec<VerdictChange>,
    /// Findings not seen in the previous run (in browsers both runs used).
    pub new_findings: Vec<FindingChange>,
    /// Findings of the previous run that did not come back.
    pub gone_findings: Vec<FindingChange>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.verdicts.is_empty() && self.new_findings.is_empty() && self.gone_findings.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerdictChange {
    pub engine: Engine,
    /// Persona id of the lane, when the plan has personas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persona: Option<String>,
    pub goal: String,
    pub before: Option<Verdict>,
    pub after: Verdict,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FindingChange {
    pub engine: Engine,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persona: Option<String>,
    pub kind: FindingKind,
    pub message: String,
}

pub struct History {
    conn: Connection,
}

impl History {
    /// Open (or create) the history database at `path`.
    pub fn open(path: &Path) -> Result<History, HistoryError> {
        Self::init(Connection::open(path)?)
    }

    /// A throwaway database, for tests.
    pub fn in_memory() -> Result<History, HistoryError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<History, HistoryError> {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(HistoryError::NewerSchema(version));
        }
        if version < 1 {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS runs (
                    id          INTEGER PRIMARY KEY,
                    plan        TEXT NOT NULL,
                    base_url    TEXT NOT NULL,
                    started_at  TEXT NOT NULL,
                    passed      INTEGER NOT NULL,
                    model       TEXT NOT NULL,
                    cost_usd    REAL,
                    run_dir     TEXT NOT NULL,
                    report_json TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS runs_by_plan ON runs (plan, base_url, id);
                PRAGMA user_version = 1;",
            )?;
        }
        Ok(History { conn })
    }

    /// Store a finished run. Returns its id.
    pub fn record(&self, report: &RunReport, run_dir: &Path) -> Result<i64, HistoryError> {
        let json = serde_json::to_string(report)?;
        self.conn.execute(
            "INSERT INTO runs (plan, base_url, started_at, passed, model, cost_usd, run_dir, report_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                report.plan,
                report.base_url,
                report.started_at,
                report.passed,
                report.model,
                report.cost_usd,
                run_dir.to_string_lossy(),
                json
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The most recent stored run of the plan with this name and site.
    pub fn latest(
        &self,
        plan: &str,
        base_url: &str,
    ) -> Result<Option<(RunRow, RunReport)>, HistoryError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, plan, base_url, started_at, passed, model, cost_usd, run_dir, report_json
                 FROM runs WHERE plan = ?1 AND base_url = ?2 ORDER BY id DESC LIMIT 1",
                params![plan, base_url],
                |r| Ok((row_of(r)?, r.get::<_, String>(8)?)),
            )
            .optional()?;
        match row {
            Some((row, json)) => Ok(Some((row, serde_json::from_str(&json)?))),
            None => Ok(None),
        }
    }

    /// The most recent runs, newest first, optionally of one plan.
    pub fn list(&self, plan: Option<&str>, limit: u32) -> Result<Vec<RunRow>, HistoryError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, plan, base_url, started_at, passed, model, cost_usd, run_dir
             FROM runs WHERE ?1 IS NULL OR plan = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![plan, limit], row_of)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

/// File name of the history database inside the runs folder.
pub const DB_FILE: &str = "history.db";

/// Set `report.changes` from the previous run of the same plan in the
/// database at `db`, then record `report`. Call before writing the report.
pub fn compare_and_record(
    db: &Path,
    report: &mut RunReport,
    run_dir: &Path,
) -> Result<(), HistoryError> {
    let history = History::open(db)?;
    if let Some((row, previous)) = history.latest(&report.plan, &report.base_url)? {
        report.changes = Some(compare(&previous, &row.run_dir, report));
    }
    history.record(report, run_dir)?;
    Ok(())
}

fn row_of(r: &rusqlite::Row<'_>) -> rusqlite::Result<RunRow> {
    Ok(RunRow {
        id: r.get(0)?,
        plan: r.get(1)?,
        base_url: r.get(2)?,
        started_at: r.get(3)?,
        passed: r.get(4)?,
        model: r.get(5)?,
        cost_usd: r.get(6)?,
        run_dir: r.get(7)?,
    })
}

/// Compare `current` with `previous` (an earlier run of the same plan).
/// Goals are matched by their text, so reordering a plan is not a change.
pub fn compare(previous: &RunReport, previous_run_dir: &str, current: &RunReport) -> Changes {
    let mut changes = Changes {
        previous_started_at: previous.started_at.clone(),
        previous_run_dir: previous_run_dir.to_string(),
        ..Changes::default()
    };
    for b in &current.browsers {
        // Lanes are matched by browser and persona.
        let persona = b.persona.as_ref().map(|p| p.id.clone());
        let before = previous.browsers.iter().find(|p| {
            p.engine == b.engine && p.persona.as_ref().map(|p| &p.id) == persona.as_ref()
        });
        for g in &b.goals {
            let was = before.and_then(|p| {
                p.goals
                    .iter()
                    .find(|pg| pg.goal == g.goal)
                    .map(|pg| pg.verdict)
            });
            if was != Some(g.verdict) {
                changes.verdicts.push(VerdictChange {
                    engine: b.engine,
                    persona: persona.clone(),
                    goal: g.goal.clone(),
                    before: was,
                    after: g.verdict,
                });
            }
        }
        // Findings are compared only where the browser ran both times.
        let Some(before) = before else { continue };
        let set = |r: &crate::run::BrowserResult| -> Vec<(FindingKind, String)> {
            let mut v: Vec<_> = r
                .goals
                .iter()
                .flat_map(|g| &g.findings)
                .map(|f| (f.kind, f.message.clone()))
                .collect();
            v.dedup();
            v
        };
        let (now, then) = (set(b), set(before));
        for (kind, message) in now.iter().filter(|f| !then.contains(f)) {
            push_unique(
                &mut changes.new_findings,
                b.engine,
                &persona,
                *kind,
                message,
            );
        }
        for (kind, message) in then.iter().filter(|f| !now.contains(f)) {
            push_unique(
                &mut changes.gone_findings,
                b.engine,
                &persona,
                *kind,
                message,
            );
        }
    }
    changes
}

fn push_unique(
    list: &mut Vec<FindingChange>,
    engine: Engine,
    persona: &Option<String>,
    kind: FindingKind,
    message: &str,
) {
    if !list.iter().any(|f| {
        f.engine == engine && &f.persona == persona && f.kind == kind && f.message == message
    }) {
        list.push(FindingChange {
            engine,
            persona: persona.clone(),
            kind,
            message: message.to_string(),
        });
    }
}

/// Plain-text lines describing `changes`, for the CLI.
pub fn describe(changes: &Changes) -> Vec<String> {
    let lane = |engine: Engine, persona: &Option<String>| match persona {
        Some(p) => format!("{engine}-{p}"),
        None => engine.to_string(),
    };
    let mut lines = Vec::new();
    for v in &changes.verdicts {
        let before = v
            .before
            .map_or("new".to_string(), |b| format!("{b:?}").to_uppercase());
        let mark = match (v.before, v.after) {
            (Some(Verdict::Pass), after) if after != Verdict::Pass => "regressed",
            (Some(_), Verdict::Pass) => "fixed",
            _ => "changed",
        };
        lines.push(format!(
            "{} {mark}: \"{}\" {before} -> {}",
            lane(v.engine, &v.persona),
            v.goal,
            format!("{:?}", v.after).to_uppercase()
        ));
    }
    for f in &changes.new_findings {
        lines.push(format!(
            "{} new finding: {}",
            lane(f.engine, &f.persona),
            f.message
        ));
    }
    for f in &changes.gone_findings {
        lines.push(format!(
            "{} gone: {}",
            lane(f.engine, &f.persona),
            f.message
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{Finding, GoalResult};
    use crate::run::BrowserResult;
    use testarena_driver::Viewport;

    fn report(started: &str, goals: &[(&str, Verdict, &[&str])]) -> RunReport {
        let plan = crate::Plan::from_yaml("name: Shop\nbase_url: http://shop.test/\ngoals: [a]\n")
            .unwrap();
        let goals = goals
            .iter()
            .map(|(goal, verdict, findings)| GoalResult {
                goal: goal.to_string(),
                verdict: *verdict,
                reason: String::new(),
                steps: vec![],
                findings: findings
                    .iter()
                    .map(|m| Finding {
                        kind: FindingKind::PageError,
                        step: 0,
                        message: m.to_string(),
                        severity: None,
                    })
                    .collect(),
            })
            .collect();
        RunReport::new(
            &plan,
            "m",
            started.into(),
            1.0,
            vec![BrowserResult {
                engine: Engine::Chromium,
                persona: None,
                viewport: Viewport::DESKTOP,
                video: None,
                trace: None,
                goals,
                error: None,
            }],
        )
    }

    #[test]
    fn stores_runs_and_finds_the_latest_per_plan() {
        let h = History::in_memory().unwrap();
        assert!(h.latest("Shop", "http://shop.test/").unwrap().is_none());
        let first = report("2026-01-01T00:00:00Z", &[("a", Verdict::Pass, &[])]);
        let second = report("2026-01-02T00:00:00Z", &[("a", Verdict::Fail, &[])]);
        h.record(&first, Path::new("runs/1")).unwrap();
        h.record(&second, Path::new("runs/2")).unwrap();
        let (row, stored) = h.latest("Shop", "http://shop.test/").unwrap().unwrap();
        assert_eq!(row.run_dir, "runs/2");
        assert!(!row.passed);
        assert_eq!(stored.started_at, "2026-01-02T00:00:00Z");
        assert!(h.latest("Shop", "http://other.test/").unwrap().is_none());
        let rows = h.list(None, 10).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].run_dir, "runs/2");
        assert_eq!(h.list(Some("Other"), 10).unwrap().len(), 0);
    }

    #[test]
    fn reopening_keeps_the_data() {
        let dir = std::env::temp_dir().join(format!("ta-history-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("history.db");
        History::open(&db)
            .unwrap()
            .record(&report("t", &[("a", Verdict::Pass, &[])]), Path::new("r"))
            .unwrap();
        assert_eq!(History::open(&db).unwrap().list(None, 5).unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The same report with its one lane played by `persona`.
    fn as_persona(mut r: RunReport, persona: &str) -> RunReport {
        r.browsers[0].persona = crate::Persona::built_in(persona);
        r
    }

    #[test]
    fn persona_lanes_are_compared_with_the_same_persona() {
        let mut before = report("t1", &[("a", Verdict::Pass, &[])]);
        let impatient = as_persona(
            report("t1", &[("a", Verdict::Fail, &["double order"])]),
            "impatient",
        );
        before.browsers.push(impatient.browsers[0].clone());
        before.browsers[0].persona = crate::Persona::built_in("power-user");
        // Now: power-user still passes, impatient still fails with the same finding.
        let mut now = before.clone();
        now.started_at = "t2".into();
        assert!(compare(&before, "r1", &now).is_empty());
        // Swap the lanes' order: still matched by persona, not position.
        now.browsers.reverse();
        assert!(compare(&before, "r1", &now).is_empty());
        // Impatient gets fixed.
        now.browsers[0].goals[0].verdict = Verdict::Pass;
        now.browsers[0].goals[0].findings.clear();
        let c = compare(&before, "r1", &now);
        assert_eq!(c.verdicts.len(), 1);
        assert_eq!(c.verdicts[0].persona.as_deref(), Some("impatient"));
        assert_eq!(c.gone_findings[0].persona.as_deref(), Some("impatient"));
        let lines = describe(&c);
        assert_eq!(lines[0], "chromium-impatient fixed: \"a\" FAIL -> PASS");
        assert_eq!(lines[1], "chromium-impatient gone: double order");
    }

    #[test]
    fn compares_verdicts_and_findings() {
        let before = report(
            "t1",
            &[
                ("log in", Verdict::Pass, &["old error"]),
                ("buy", Verdict::Fail, &["kept"]),
            ],
        );
        let after = report(
            "t2",
            &[
                ("buy", Verdict::Pass, &["kept"]),
                ("log in", Verdict::Fail, &["new error"]),
                ("search", Verdict::Pass, &[]),
            ],
        );
        let c = compare(&before, "runs/1", &after);
        assert_eq!(c.previous_run_dir, "runs/1");
        assert_eq!(c.verdicts.len(), 3);
        let lines = describe(&c);
        assert!(
            lines.contains(&"chromium fixed: \"buy\" FAIL -> PASS".to_string()),
            "{lines:?}"
        );
        assert!(lines.contains(&"chromium regressed: \"log in\" PASS -> FAIL".to_string()));
        assert!(lines.contains(&"chromium changed: \"search\" new -> PASS".to_string()));
        assert!(lines.contains(&"chromium new finding: new error".to_string()));
        assert!(lines.contains(&"chromium gone: old error".to_string()));
        assert!(compare(&after, "x", &after).is_empty());
    }
}
