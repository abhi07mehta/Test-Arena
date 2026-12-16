//! Run reports: `report.json` for machines and a self-contained
//! `report.html` for people.
//!
//! The HTML has no scripts and a Content-Security-Policy that forbids them;
//! everything that came from the page under test or the model is escaped,
//! because both are untrusted. Screenshots are embedded as data URIs, so the
//! file can be attached to a bug report or opened anywhere on its own.

use crate::plan::Plan;
use crate::run::BrowserResult;
use serde::Serialize;
use std::path::Path;
use testarena_ai::{Action, AgentDecision, Price, Severity, Usage, Verdict};

/// Bumped when the JSON shape changes incompatibly.
pub const REPORT_VERSION: u32 = 1;

/// Everything a run produced, as written to `report.json`.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct RunReport {
    pub version: u32,
    pub plan: String,
    pub base_url: String,
    pub model: String,
    /// UTC, `YYYY-MM-DDTHH:MM:SSZ`.
    pub started_at: String,
    pub duration_secs: f64,
    pub passed: bool,
    pub goals: Vec<String>,
    pub browsers: Vec<BrowserResult>,
    /// Model calls and tokens for the whole run.
    #[serde(default)]
    pub usage: Usage,
    /// Estimated cost in US dollars; `None` when the model has no known price.
    #[serde(default)]
    pub cost_usd: Option<f64>,
    /// Differences from the previous run of the same plan, when there was one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<crate::history::Changes>,
}

/// "12 calls · 34,567 in / 890 out tokens · ≈ $0.08".
pub fn usage_line(usage: Usage, cost_usd: Option<f64>) -> String {
    let cost = match cost_usd {
        Some(c) if c > 0.0 && c < 0.01 => " · < $0.01".to_string(),
        Some(c) => format!(" · ≈ ${c:.2}"),
        None => " · cost unknown".to_string(),
    };
    format!(
        "{} call(s) · {} in / {} out tokens{cost}",
        usage.calls,
        thousands(usage.input_tokens),
        thousands(usage.output_tokens)
    )
}

fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl RunReport {
    /// The browsers' viewport, e.g. "phone (390×844)"; all browsers of a run share one.
    pub fn viewport_label(&self) -> String {
        self.browsers
            .first()
            .map(|b| b.viewport.to_string())
            .unwrap_or_else(|| "-".into())
    }

    /// Record the run's model usage, priced with `price` when known.
    pub fn with_usage(mut self, usage: Usage, price: Option<Price>) -> Self {
        self.usage = usage;
        self.cost_usd = price.map(|p| p.cost(usage));
        self
    }

    pub fn new(
        plan: &Plan,
        model: &str,
        started_at: String,
        duration_secs: f64,
        browsers: Vec<BrowserResult>,
    ) -> Self {
        Self {
            version: REPORT_VERSION,
            plan: plan.name.clone(),
            base_url: plan.base_url.clone(),
            model: model.to_string(),
            started_at,
            duration_secs,
            passed: browsers.iter().all(BrowserResult::passed),
            goals: plan.goals.clone(),
            browsers,
            usage: Usage::default(),
            cost_usd: None,
            changes: None,
        }
    }

    /// Read a `report.json` written by [`RunReport::write`].
    pub fn read(path: &Path) -> std::io::Result<RunReport> {
        let text = std::fs::read_to_string(path)?;
        serde_json::from_str(&text).map_err(std::io::Error::other)
    }

    /// Write `report.json` and `report.html` into `run_dir`, the folder the
    /// screenshots' relative paths start from.
    pub fn write(&self, run_dir: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(run_dir.join("report.json"), json)?;
        std::fs::write(run_dir.join("report.html"), self.to_html(run_dir))
    }
}

/// One readable line per decision, e.g. `Click e5 — open the menu`.
pub(crate) fn describe(d: &AgentDecision) -> String {
    match d {
        AgentDecision::Finish { verdict, reason } => {
            format!("Finish: {} — {reason}", label(*verdict))
        }
        AgentDecision::Report { bug, severity } => {
            format!("Reported a {} bug: {bug}", severity_label(*severity))
        }
        AgentDecision::Act { action, reason } => {
            let what = match action {
                Action::Click { element } => format!("Click {element}"),
                Action::Fill { element, value } => format!("Fill {element} with \"{value}\""),
                Action::Press { key } => format!("Press {key}"),
                Action::Navigate { url } => format!("Go to {url}"),
                Action::Scroll { dy } => format!("Scroll {dy}px"),
                Action::Wait { ms } => format!("Wait {ms} ms"),
            };
            format!("{what} — {reason}")
        }
    }
}

pub(crate) fn severity_label(s: Severity) -> &'static str {
    match s {
        Severity::High => "high",
        Severity::Medium => "medium",
        Severity::Low => "low",
    }
}

fn label(v: Verdict) -> &'static str {
    match v {
        Verdict::Pass => "Pass",
        Verdict::Fail => "Fail",
        Verdict::Blocked => "Blocked",
    }
}

/// Escape text for HTML element content and double-quoted attributes.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Standard base64 with padding.
pub(crate) fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = match *chunk {
            [a, b, c] => (u32::from(a) << 16) | (u32::from(b) << 8) | u32::from(c),
            [a, b] => (u32::from(a) << 16) | (u32::from(b) << 8),
            [a] => u32::from(a) << 16,
            _ => unreachable!(),
        };
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{FindingKind, GoalResult, StepRecord};

    #[test]
    fn accessibility_problems_get_their_own_section() {
        let a11y = |engine| BrowserResult {
            engine,
            persona: None,
            viewport: testarena_driver::Viewport::DESKTOP,
            video: None,
            trace: None,
            goals: vec![GoalResult {
                goal: "g".into(),
                verdict: Verdict::Pass,
                reason: "ok".into(),
                steps: vec![],
                findings: vec![crate::Finding {
                    kind: FindingKind::Accessibility,
                    step: 0,
                    message: "Images need alt <text> (image-alt): 1 element(s) on /".into(),
                    severity: Some(Severity::High),
                }],
            }],
            error: None,
        };
        let plan = Plan::from_yaml("name: t\nbase_url: http://x/\ngoals: [g]\n").unwrap();
        let r = RunReport::new(
            &plan,
            "m",
            "t".into(),
            1.0,
            vec![a11y(Engine::Chromium), a11y(Engine::Firefox)],
        );
        let html = r.to_html(Path::new("/nonexistent"));
        assert!(html.contains("<h2 id=\"a11y\">Accessibility</h2>"));
        assert!(html.contains("<span class=\"where\">Chromium, Firefox</span>"));
        assert_eq!(html.matches("Images need alt &lt;text&gt;").count(), 1);
        assert!(!html.contains("id=\"findings\""));
    }

    #[test]
    fn shows_changes_since_the_last_run() {
        let plan = Plan::from_yaml("name: t\nbase_url: http://x/\ngoals: [g]\n").unwrap();
        let mut r = RunReport::new(&plan, "m", "t".into(), 1.0, vec![]);
        assert!(!r
            .to_html(Path::new("/nonexistent"))
            .contains("Since the last run"));
        r.changes = Some(crate::history::Changes {
            previous_started_at: "2026-01-01T00:00:00Z".into(),
            ..Default::default()
        });
        let html = r.to_html(Path::new("/nonexistent"));
        assert!(html.contains("<h2 id=\"changes\">Since the last run</h2>"));
        assert!(html.contains("No changes in verdicts or findings."));
    }

    #[test]
    fn usage_lines() {
        let u = Usage {
            calls: 3,
            input_tokens: 1_234_567,
            output_tokens: 890,
        };
        assert_eq!(
            usage_line(u, Some(2.5)),
            "3 call(s) · 1,234,567 in / 890 out tokens · ≈ $2.50"
        );
        assert!(usage_line(u, Some(0.001)).ends_with("< $0.01"));
        assert!(usage_line(u, Some(0.0)).ends_with("$0.00"));
        assert!(usage_line(u, None).ends_with("cost unknown"));
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(100), "100");
        assert_eq!(thousands(1000), "1,000");
    }
    use crate::agent::Finding;
    use testarena_driver::{Engine, PageEvent};

    fn plan() -> Plan {
        Plan::from_yaml(
            "name: Shop <script>\nbase_url: http://localhost:3000/\nbrowsers: [chromium, firefox]\ngoals: [Log in, Pay]",
        )
        .unwrap()
    }

    fn step(index: u32, decision: AgentDecision, screenshot: Option<&str>) -> StepRecord {
        StepRecord {
            index,
            url: "http://localhost:3000/".into(),
            title: "Shop".into(),
            screenshot: screenshot.map(Into::into),
            decision,
            ok: true,
            error: None,
            events: vec![],
            locator: None,
        }
    }

    fn report(run_dir: &Path) -> RunReport {
        std::fs::create_dir_all(run_dir.join("chromium")).unwrap();
        std::fs::write(
            run_dir.join("chromium/g01-s01.png"),
            [0x89, b'P', b'N', b'G'],
        )
        .unwrap();
        let mut failing = step(
            0,
            AgentDecision::Act {
                action: Action::Click {
                    element: "e2".into(),
                },
                reason: "pay <img src=x onerror=alert(1)>".into(),
            },
            None,
        );
        failing.ok = false;
        failing.error = Some("element not found".into());
        failing.events = vec![PageEvent {
            kind: "http".into(),
            message: "500 POST http://localhost:3000/api/pay".into(),
        }];
        let browsers = vec![
            BrowserResult {
                engine: Engine::Chromium,
                persona: None,
                viewport: testarena_driver::Viewport::DESKTOP,
                video: None,
                trace: None,
                goals: vec![
                    GoalResult {
                        steps: vec![step(
                            0,
                            AgentDecision::Finish {
                                verdict: Verdict::Pass,
                                reason: "logged in".into(),
                            },
                            Some("chromium/g01-s01.png"),
                        )],
                        ..GoalResult::not_run("Log in", Verdict::Pass, "logged in")
                    },
                    GoalResult {
                        steps: vec![failing],
                        findings: vec![Finding {
                            kind: FindingKind::BlockedNavigation,
                            step: 0,
                            message: "navigation to https://ads.example/ blocked".into(),
                            severity: None,
                        }],
                        ..GoalResult::not_run("Pay", Verdict::Fail, "payment returned 500")
                    },
                ],
                error: None,
            },
            BrowserResult {
                engine: Engine::Firefox,
                persona: None,
                viewport: testarena_driver::Viewport::DESKTOP,
                video: None,
                trace: None,
                goals: vec![],
                error: Some("could not launch firefox".into()),
            },
        ];
        RunReport::new(
            &plan(),
            "openai/fake",
            "2026-12-15T13:00:00Z".into(),
            12.4,
            browsers,
        )
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("testarena-report-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn json_report_has_the_whole_run() {
        let dir = tmp("json");
        let r = report(&dir);
        assert!(!r.passed);
        r.write(&dir).unwrap();
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("report.json")).unwrap())
                .unwrap();
        assert_eq!(v["version"], 1);
        assert_eq!(v["model"], "openai/fake");
        assert_eq!(v["browsers"][0]["engine"], "chromium");
        assert_eq!(v["browsers"][0]["goals"][1]["verdict"], "fail");
        assert_eq!(
            v["browsers"][0]["goals"][1]["findings"][0]["kind"],
            "blocked_navigation"
        );
        assert_eq!(v["browsers"][1]["error"], "could not launch firefox");
        assert!(dir.join("report.html").is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn html_report_is_self_contained_and_escaped() {
        let dir = tmp("html");
        let html = report(&dir).to_html(&dir);
        // No way for page or model text to run code.
        assert!(html.contains("default-src 'none'"));
        assert!(!html.contains("<script"));
        assert!(!html.contains("<img src=x"));
        assert!(html.contains("Shop &lt;script&gt;"));
        assert!(html.contains("pay &lt;img src=x onerror=alert(1)&gt;"));
        // Content.
        assert!(html.contains("goal results did not pass"));
        assert!(html.contains("<a href=\"#chromium-goal-2\" aria-label=\"Pay in Chromium: Fail\"><span class=\"pill fail\">"));
        assert!(html.contains("<article id=\"chromium-goal-2\" class=\"goal\">"));
        // Firefox never ran its goals.
        assert!(html.contains("Not run</span>"));
        assert!(
            html.contains("<strong>Firefox could not finish.</strong> could not launch firefox")
        );
        assert!(html.contains("500 POST http://localhost:3000/api/pay"));
        assert!(html.contains("navigation to https://ads.example/ blocked"));
        assert!(html.contains("Failed: element not found"));
        assert!(html.contains("could not launch firefox"));
        // The screenshot is embedded, not linked.
        assert!(html.contains("src=\"data:image/png;base64,iVBORw==\""));
        // Failing goals start expanded.
        assert!(html.contains("<details open>"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn base64_matches_rfc4648_vectors() {
        let cases = [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ];
        for (input, expected) in cases {
            assert_eq!(base64(input.as_bytes()), expected, "{input}");
        }
    }

    #[test]
    fn escapes_html() {
        assert_eq!(
            esc(r#"<a href="x">'&'</a>"#),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;"
        );
    }
}
