//! Run reports: `report.json` for machines and a self-contained
//! `report.html` for people.
//!
//! The HTML has no scripts and a Content-Security-Policy that forbids them;
//! everything that came from the page under test or the model is escaped,
//! because both are untrusted. Screenshots are embedded as data URIs, so the
//! file can be attached to a bug report or opened anywhere on its own.

use crate::agent::{FindingKind, GoalResult, StepRecord};
use crate::plan::Plan;
use crate::run::BrowserResult;
use serde::Serialize;
use std::fmt::Write;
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

    /// Render the HTML report. Screenshots are read from `run_dir` and
    /// embedded; missing ones are skipped.
    pub fn to_html(&self, run_dir: &Path) -> String {
        let mut h = String::with_capacity(64 * 1024);
        let title = format!("{} — Test-Arena report", self.plan);
        let _ = write!(
            h,
            r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'">
<title>{title}</title>
<style>{CSS}</style>
</head>
<body>
<header>
<p class="eyebrow">Test-Arena report</p>
<h1>{plan}</h1>
<p class="overall {overall_class}">{overall}</p>
<dl class="meta">
<div><dt>Site</dt><dd>{base_url}</dd></div>
<div><dt>Model</dt><dd>{model}</dd></div>
<div><dt>Started</dt><dd>{started}</dd></div>
<div><dt>Duration</dt><dd>{duration:.0} s</dd></div>
<div><dt>Viewport</dt><dd>{viewport}</dd></div>
<div><dt>Model use</dt><dd>{usage}</dd></div>
</dl>
</header>
<main>
"#,
            title = esc(&title),
            plan = esc(&self.plan),
            overall_class = if self.passed { "pass" } else { "fail" },
            overall = if self.passed {
                "All goals passed"
            } else {
                "Some goals did not pass"
            },
            base_url = esc(&self.base_url),
            model = esc(&self.model),
            started = esc(&self.started_at),
            duration = self.duration_secs,
            usage = esc(&usage_line(self.usage, self.cost_usd)),
            viewport = esc(&self.viewport_label()),
        );

        self.changes_section(&mut h);
        self.summary_table(&mut h);
        self.findings_list(&mut h);
        self.accessibility_list(&mut h);
        for browser in &self.browsers {
            browser_section(&mut h, browser, run_dir);
        }
        h.push_str(
            "</main>\n<footer>Generated by Test-Arena. Page content and model output are shown as untrusted text.</footer>\n</body>\n</html>\n",
        );
        h
    }

    fn summary_table(&self, h: &mut String) {
        h.push_str("<section>\n<h2>Summary</h2>\n<table class=\"grid\">\n<thead><tr><th scope=\"col\">Goal</th>");
        for b in &self.browsers {
            let _ = write!(h, "<th scope=\"col\">{}</th>", b.engine);
        }
        h.push_str("</tr></thead>\n<tbody>\n");
        for (i, goal) in self.goals.iter().enumerate() {
            let _ = write!(h, "<tr><th scope=\"row\">{}</th>", esc(goal));
            for b in &self.browsers {
                match b.goals.get(i) {
                    Some(g) => {
                        let _ = write!(
                            h,
                            "<td><a href=\"#{id}\">{badge}</a></td>",
                            id = goal_id(b, i),
                            badge = badge(g.verdict)
                        );
                    }
                    None => h.push_str("<td><span class=\"badge error\">Error</span></td>"),
                }
            }
            h.push_str("</tr>\n");
        }
        h.push_str("<tr class=\"steps\"><th scope=\"row\">Steps</th>");
        for b in &self.browsers {
            let _ = write!(h, "<td>{}</td>", b.steps());
        }
        h.push_str("</tr>\n</tbody>\n</table>\n</section>\n");
    }

    fn changes_section(&self, h: &mut String) {
        let Some(c) = &self.changes else { return };
        let _ = write!(
            h,
            "<section>\n<h2>Since the last run</h2>\n<p class=\"muted\">Compared with the run of {}.</p>\n",
            esc(&c.previous_started_at)
        );
        if c.is_empty() {
            h.push_str("<p>No changes in verdicts or findings.</p>\n</section>\n");
            return;
        }
        h.push_str("<ul class=\"findings\">\n");
        for line in crate::history::describe(c) {
            let _ = writeln!(h, "<li>{}</li>", esc(&line));
        }
        h.push_str("</ul>\n</section>\n");
    }

    /// Accessibility problems, each listed once with the browsers that saw it.
    fn accessibility_list(&self, h: &mut String) {
        let mut rows: Vec<(String, Option<Severity>, Vec<String>)> = Vec::new();
        for b in &self.browsers {
            for f in b
                .goals
                .iter()
                .flat_map(|g| &g.findings)
                .filter(|f| f.kind == FindingKind::Accessibility)
            {
                let engine = b.engine.to_string();
                match rows.iter_mut().find(|r| r.0 == f.message) {
                    Some(r) if !r.2.contains(&engine) => r.2.push(engine),
                    Some(_) => {}
                    None => rows.push((f.message.clone(), f.severity, vec![engine])),
                }
            }
        }
        if rows.is_empty() {
            return;
        }
        // Most severe first, then in the order found.
        rows.sort_by_key(|r| std::cmp::Reverse(r.1));
        let _ = write!(
            h,
            "<section>\n<h2>Accessibility</h2>\n<p class=\"muted\">axe-core, WCAG 2.1 A and AA. Automated checks find some problems, not all.</p>\n<ul class=\"findings\">\n"
        );
        for (message, severity, engines) in rows {
            let severity = severity
                .map(|s| format!(" <span class=\"sev\">{}</span>", severity_label(s)))
                .unwrap_or_default();
            let _ = writeln!(
                h,
                "<li><strong>{}</strong>{severity} {}</li>",
                engines.join(", "),
                esc(&message)
            );
        }
        h.push_str("</ul>\n</section>\n");
    }

    fn findings_list(&self, h: &mut String) {
        let mut items = String::new();
        for b in &self.browsers {
            if let Some(e) = &b.error {
                let _ = writeln!(
                    items,
                    "<li><strong>{}</strong> error: {}</li>",
                    b.engine,
                    esc(e)
                );
            }
            for (i, g) in b.goals.iter().enumerate() {
                for f in g
                    .findings
                    .iter()
                    .filter(|f| f.kind != FindingKind::Accessibility)
                {
                    let severity = f
                        .severity
                        .map(|s| format!(" <span class=\"sev\">{}</span>", severity_label(s)))
                        .unwrap_or_default();
                    let _ = writeln!(
                        items,
                        "<li><strong>{}</strong> <a href=\"#{}\">goal {}</a>, step {}:{severity} {}</li>",
                        b.engine,
                        goal_id(b, i),
                        i + 1,
                        f.step + 1,
                        esc(&f.message)
                    );
                }
            }
        }
        if !items.is_empty() {
            let _ = write!(
                h,
                "<section>\n<h2>Findings</h2>\n<ul class=\"findings\">\n{items}</ul>\n</section>\n"
            );
        }
    }
}

fn browser_section(h: &mut String, b: &BrowserResult, run_dir: &Path) {
    let _ = write!(
        h,
        "<section class=\"browser\">\n<h2>{engine}</h2>\n",
        engine = b.engine
    );
    if let Some(e) = &b.error {
        let _ = writeln!(h, "<p class=\"error-text\">Error: {}</p>", esc(e));
    }
    // Links, not embeds: the page's CSP allows no media, and traces open in
    // Playwright's trace viewer.
    let mut files = Vec::new();
    if let Some(v) = &b.video {
        files.push(format!("<a href=\"{}\">Video</a>", esc(v)));
    }
    if let Some(t) = &b.trace {
        files.push(format!(
            "<a href=\"{}\">Trace</a> (open with <code>npx playwright show-trace {}</code>)",
            esc(t),
            esc(t)
        ));
    }
    if !files.is_empty() {
        let _ = writeln!(h, "<p class=\"muted\">{}</p>", files.join(" · "));
    }
    for (i, g) in b.goals.iter().enumerate() {
        goal_section(h, b, i, g, run_dir);
    }
    h.push_str("</section>\n");
}

fn goal_section(h: &mut String, b: &BrowserResult, i: usize, g: &GoalResult, run_dir: &Path) {
    let _ = write!(
        h,
        "<article id=\"{id}\" class=\"goal\">\n<h3>{badge} Goal {n}: {goal}</h3>\n<p class=\"reason\">{reason}</p>\n",
        id = goal_id(b, i),
        badge = badge(g.verdict),
        n = i + 1,
        goal = esc(&g.goal),
        reason = esc(&g.reason),
    );
    if !g.steps.is_empty() {
        let open = if g.verdict == Verdict::Pass {
            ""
        } else {
            " open"
        };
        let _ = write!(
            h,
            "<details{open}>\n<summary>{} step(s)</summary>\n<ol class=\"steps\">\n",
            g.steps.len()
        );
        for step in &g.steps {
            step_item(h, step, run_dir);
        }
        h.push_str("</ol>\n</details>\n");
    }
    h.push_str("</article>\n");
}

fn step_item(h: &mut String, s: &StepRecord, run_dir: &Path) {
    let status = if s.ok { "" } else { " failed" };
    let _ = write!(
        h,
        "<li class=\"step{status}\">\n<p class=\"what\">{what}</p>\n<p class=\"where\">{title} · <span class=\"url\">{url}</span></p>\n",
        what = esc(&describe(&s.decision)),
        title = esc(if s.title.is_empty() { "(untitled)" } else { &s.title }),
        url = esc(&s.url),
    );
    if let Some(e) = &s.error {
        let _ = writeln!(h, "<p class=\"error-text\">Failed: {}</p>", esc(e));
    }
    if !s.events.is_empty() {
        h.push_str("<ul class=\"events\">\n");
        for e in &s.events {
            let _ = writeln!(
                h,
                "<li><span class=\"kind\">{}</span> {}</li>",
                esc(&e.kind),
                esc(&e.message)
            );
        }
        h.push_str("</ul>\n");
    }
    if let Some(src) = s
        .screenshot
        .as_deref()
        .and_then(|rel| std::fs::read(run_dir.join(rel)).ok())
    {
        let _ = writeln!(
            h,
            "<details class=\"shot\"><summary>Screenshot</summary><img alt=\"Page before step {}\" src=\"data:image/png;base64,{}\"></details>",
            s.index + 1,
            base64(&src)
        );
    }
    h.push_str("</li>\n");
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

fn severity_label(s: Severity) -> &'static str {
    match s {
        Severity::High => "high",
        Severity::Medium => "medium",
        Severity::Low => "low",
    }
}

fn goal_id(b: &BrowserResult, i: usize) -> String {
    format!("{}-goal-{}", b.engine, i + 1)
}

fn label(v: Verdict) -> &'static str {
    match v {
        Verdict::Pass => "Pass",
        Verdict::Fail => "Fail",
        Verdict::Blocked => "Blocked",
    }
}

fn badge(v: Verdict) -> String {
    let class = match v {
        Verdict::Pass => "pass",
        Verdict::Fail => "fail",
        Verdict::Blocked => "blocked",
    };
    format!("<span class=\"badge {class}\">{}</span>", label(v))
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
fn base64(bytes: &[u8]) -> String {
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

const CSS: &str = r#"
:root { color-scheme: light dark; --bg:#fbfbfa; --fg:#1d1d1b; --muted:#5f5f5a; --line:#e3e2de; --card:#fff;
  --pass:#1c7c3c; --pass-bg:#e5f4ea; --fail:#b42318; --fail-bg:#fdecea; --blocked:#8a5a00; --blocked-bg:#fdf3dc; }
@media (prefers-color-scheme: dark) { :root { --bg:#161615; --fg:#ececea; --muted:#a3a39e; --line:#33332f; --card:#1e1e1c;
  --pass:#6fd18f; --pass-bg:#173523; --fail:#ff8a80; --fail-bg:#3d1a17; --blocked:#f0c060; --blocked-bg:#3a2e12; } }
* { box-sizing: border-box; }
body { margin:0; background:var(--bg); color:var(--fg); font:15px/1.5 system-ui,-apple-system,"Segoe UI",Roboto,sans-serif; }
header, main, footer { max-width: 1000px; margin: 0 auto; padding: 0 24px; }
header { padding-top: 32px; }
.eyebrow { margin:0; color:var(--muted); font-size:13px; letter-spacing:.04em; text-transform:uppercase; }
h1 { margin:4px 0 8px; font-size:28px; }
h2 { font-size:19px; margin:32px 0 12px; }
h3 { font-size:16px; margin:0 0 6px; display:flex; gap:8px; align-items:baseline; }
.overall { display:inline-block; margin:0 0 16px; padding:4px 10px; border-radius:6px; font-weight:600; }
.overall.pass { background:var(--pass-bg); color:var(--pass); } .overall.fail { background:var(--fail-bg); color:var(--fail); }
.meta { display:grid; grid-template-columns:repeat(auto-fit,minmax(200px,1fr)); gap:8px 24px; margin:0; }
.meta dt { color:var(--muted); font-size:13px; } .meta dd { margin:0; overflow-wrap:anywhere; }
table.grid { border-collapse:collapse; width:100%; background:var(--card); border:1px solid var(--line); border-radius:8px; }
.grid th, .grid td { text-align:left; padding:8px 12px; border-bottom:1px solid var(--line); font-variant-numeric: tabular-nums; }
.grid thead th { font-size:13px; color:var(--muted); font-weight:600; }
.grid tbody th { font-weight:500; } .grid tr.steps th, .grid tr.steps td { color:var(--muted); border-bottom:0; }
.badge { display:inline-block; min-width:64px; text-align:center; padding:1px 8px; border-radius:999px; font-size:12px; font-weight:600; }
.badge.pass { background:var(--pass-bg); color:var(--pass); } .badge.fail { background:var(--fail-bg); color:var(--fail); }
.badge.blocked { background:var(--blocked-bg); color:var(--blocked); } .badge.error { background:var(--fail-bg); color:var(--fail); }
a { color:inherit; } .grid a { text-decoration:none; } .grid a:focus-visible, summary:focus-visible { outline:2px solid currentColor; outline-offset:2px; }
.findings li { margin:4px 0; } .sev { font-size:12px; font-weight:600; text-transform:uppercase; color:var(--fail); }
.goal { background:var(--card); border:1px solid var(--line); border-radius:8px; padding:16px; margin:12px 0; }
.reason { margin:0 0 8px; } summary { cursor:pointer; color:var(--muted); }
ol.steps { padding-left:24px; } .step { margin:12px 0; } .step p { margin:0; }
.step.failed .what { color:var(--fail); } .where { color:var(--muted); font-size:13px; } .url { overflow-wrap:anywhere; }
.error-text { color:var(--fail); }
.muted { color:var(--muted); }
.events { margin:4px 0; padding-left:18px; font-size:13px; } .kind { font-family:ui-monospace,Menlo,Consolas,monospace; color:var(--muted); }
.shot img { display:block; max-width:100%; margin-top:8px; border:1px solid var(--line); border-radius:4px; }
footer { color:var(--muted); font-size:13px; padding:32px 24px; }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessibility_problems_get_their_own_section() {
        let a11y = |engine| BrowserResult {
            engine,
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
        assert!(html.contains("<h2>Accessibility</h2>"));
        assert!(html.contains("<strong>chromium, firefox</strong>"));
        assert_eq!(html.matches("Images need alt &lt;text&gt;").count(), 1);
        assert!(!html.contains("<h2>Findings</h2>"));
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
        assert!(html.contains("<h2>Since the last run</h2>"));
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
    use crate::agent::{Finding, FindingKind};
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
        assert!(html.contains("Some goals did not pass"));
        assert!(html.contains("href=\"#chromium-goal-2\"><span class=\"badge fail\">Fail</span>"));
        assert!(html.contains("<span class=\"badge error\">Error</span>"));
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
