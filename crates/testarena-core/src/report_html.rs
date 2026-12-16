//! `report.html`: one self-contained, script-free page per run, on the same
//! design tokens and status mapping as the desktop app (docs/DESIGN.md).
//!
//! Everything from the page under test or the model is escaped with [`esc`];
//! the page's Content-Security-Policy forbids scripts and remote content.
//! Screenshots are embedded as data URIs so the file stands on its own.

use crate::agent::{FindingKind, GoalResult, StepRecord};
use crate::report::{base64, describe, esc, severity_label, usage_line, RunReport};
use crate::run::BrowserResult;
use std::fmt::Write;
use std::path::Path;
use testarena_ai::{Severity, Verdict};
use testarena_driver::Engine;

/// Status as shown everywhere: icon + word + colour.
#[derive(Clone, Copy)]
enum Status {
    Pass,
    Fail,
    Blocked,
    Error,
}

impl From<Verdict> for Status {
    fn from(v: Verdict) -> Self {
        match v {
            Verdict::Pass => Status::Pass,
            Verdict::Fail => Status::Fail,
            Verdict::Blocked => Status::Blocked,
        }
    }
}

impl Status {
    fn class(self) -> &'static str {
        match self {
            Status::Pass => "pass",
            Status::Fail => "fail",
            Status::Blocked => "blocked",
            Status::Error => "error",
        }
    }

    fn word(self) -> &'static str {
        match self {
            Status::Pass => "Pass",
            Status::Fail => "Fail",
            Status::Blocked => "Blocked",
            Status::Error => "Not run",
        }
    }

    /// Lucide circle icons (ISC), drawn with `currentColor`.
    fn icon(self) -> &'static str {
        match self {
            Status::Pass => concat!(
                r#"<svg class="ic" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="10"/>"#,
                r#"<path d="m9 12 2 2 4-4"/></svg>"#
            ),
            Status::Fail => concat!(
                r#"<svg class="ic" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="10"/>"#,
                r#"<path d="m15 9-6 6"/><path d="m9 9 6 6"/></svg>"#
            ),
            Status::Blocked => concat!(
                r#"<svg class="ic" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="10"/>"#,
                r#"<path d="m4.9 4.9 14.2 14.2"/></svg>"#
            ),
            Status::Error => concat!(
                r#"<svg class="ic" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="10"/>"#,
                r#"<path d="M12 8v4"/><path d="M12 16h.01"/></svg>"#
            ),
        }
    }

    fn pill(self, label: Option<&str>) -> String {
        format!(
            "<span class=\"pill {}\">{}{}</span>",
            self.class(),
            self.icon(),
            esc(label.unwrap_or(self.word()))
        )
    }
}

fn engine_label(e: Engine) -> &'static str {
    match e {
        Engine::Chromium => "Chromium",
        Engine::Firefox => "Firefox",
        Engine::Webkit => "WebKit",
    }
}

fn kind_label(k: FindingKind) -> &'static str {
    match k {
        FindingKind::Bug => "Bug",
        FindingKind::PageError => "Page error",
        FindingKind::HttpError => "Server error",
        FindingKind::BlockedNavigation => "Blocked navigation",
        FindingKind::Accessibility => "Accessibility",
    }
}

/// `Chromium`, or `Chromium · Impatient user` with a persona.
fn lane_label(b: &BrowserResult) -> String {
    match &b.persona {
        Some(p) => format!("{} · {}", engine_label(b.engine), p.name),
        None => engine_label(b.engine).to_string(),
    }
}

fn goal_id(b: &BrowserResult, i: usize) -> String {
    format!("{}-goal-{}", b.lane_id(), i + 1)
}

/// `2026-01-01T10:00:00Z` -> `2026-01-01 10:00:00 UTC`.
fn timestamp(t: &str) -> String {
    t.replacen('T', " ", 1).replace('Z', " UTC")
}

fn duration_label(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s < 60 {
        format!("{s} s")
    } else if s < 3600 {
        format!("{} min {:02} s", s / 60, s % 60)
    } else {
        format!("{} h {:02} min", s / 3600, (s / 60) % 60)
    }
}

/// A finding with every browser it came up in.
struct Merged<'a> {
    kind: FindingKind,
    severity: Option<Severity>,
    message: &'a str,
    /// (browser, goal index, step) of each occurrence.
    seen: Vec<(&'a BrowserResult, usize, u32)>,
}

/// Findings of the given kinds, the same one in several browsers merged,
/// most severe first and otherwise in the order found.
fn merged<'a>(report: &'a RunReport, accessibility: bool) -> Vec<Merged<'a>> {
    let mut rows: Vec<Merged<'a>> = Vec::new();
    for b in &report.browsers {
        for (gi, g) in b.goals.iter().enumerate() {
            for f in &g.findings {
                if (f.kind == FindingKind::Accessibility) != accessibility {
                    continue;
                }
                match rows.iter_mut().find(|r| {
                    r.kind == f.kind && r.severity == f.severity && r.message == f.message
                }) {
                    Some(r) => r.seen.push((b, gi, f.step)),
                    None => rows.push(Merged {
                        kind: f.kind,
                        severity: f.severity,
                        message: &f.message,
                        seen: vec![(b, gi, f.step)],
                    }),
                }
            }
        }
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.severity));
    rows
}

impl RunReport {
    /// Render the HTML report. Screenshots are read from `run_dir` and
    /// embedded; missing ones are skipped.
    pub fn to_html(&self, run_dir: &Path) -> String {
        let mut h = String::with_capacity(64 * 1024);
        let mut shots = Shots::new(run_dir, EMBED_BUDGET);
        // One result per goal per browser; goals a browser never ran count as not passed.
        let total = self.goals.len() * self.browsers.len();
        let passed = self
            .browsers
            .iter()
            .flat_map(|b| &b.goals)
            .filter(|g| g.verdict == Verdict::Pass)
            .count();
        let overall = if self.passed {
            Status::Pass.pill(Some(&format!("All {total} goal results passed")))
        } else {
            Status::Fail.pill(Some(&format!(
                "{} of {total} goal results did not pass",
                total - passed
            )))
        };
        let mut engines: Vec<&str> = Vec::new();
        let mut personas: Vec<&str> = Vec::new();
        for b in &self.browsers {
            let e = engine_label(b.engine);
            if !engines.contains(&e) {
                engines.push(e);
            }
            if let Some(p) = &b.persona {
                if !personas.contains(&p.name.as_str()) {
                    personas.push(&p.name);
                }
            }
        }
        let browsers = engines.join(", ");
        let persona_stat = if personas.is_empty() {
            String::new()
        } else {
            format!(
                "\n<div><dt>Personas</dt><dd>{}</dd></div>",
                esc(&personas.join(", "))
            )
        };
        let _ = write!(
            h,
            r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'">
<meta name="color-scheme" content="light dark">
<title>{title}</title>
<style>{CSS}</style>
</head>
<body>
<header class="top"><div class="wrap">
<p class="brand">{LOGO}Test-Arena report</p>
<h1>{plan}</h1>
<p class="site">{base_url}</p>
<p class="overall">{overall}</p>
<dl class="stats">
<div><dt>Started</dt><dd>{started}</dd></div>
<div><dt>Duration</dt><dd>{duration}</dd></div>
<div><dt>Browsers</dt><dd>{browsers}</dd></div>{persona_stat}
<div><dt>Viewport</dt><dd>{viewport}</dd></div>
<div><dt>Model</dt><dd>{model}</dd></div>
<div><dt>Model use</dt><dd>{usage}</dd></div>
</dl>
</div></header>
<main class="wrap">
"#,
            title = esc(&format!("{} — Test-Arena report", self.plan)),
            plan = esc(&self.plan),
            base_url = esc(&self.base_url),
            started = esc(&timestamp(&self.started_at)),
            duration = duration_label(self.duration_secs),
            browsers = esc(&browsers),
            viewport = esc(&self.viewport_label()),
            model = esc(&self.model),
            usage = esc(&usage_line(self.usage, self.cost_usd)),
        );

        for b in self.browsers.iter().filter(|b| b.error.is_some()) {
            let _ = writeln!(
                h,
                "<p class=\"banner error\" role=\"alert\"><strong>{} could not finish.</strong> {}</p>",
                esc(&lane_label(b)),
                esc(b.error.as_deref().unwrap_or_default())
            );
        }
        self.changes_section(&mut h);
        self.personas_section(&mut h);
        self.summary_table(&mut h);
        self.findings_section(&mut h);
        self.accessibility_section(&mut h);
        for browser in &self.browsers {
            browser_section(&mut h, browser, &mut shots);
        }
        h.push_str(
            "</main>\n<footer class=\"wrap\">Generated by Test-Arena. Text from the page under test and the model is shown as untrusted text.</footer>\n</body>\n</html>\n",
        );
        h
    }

    fn summary_table(&self, h: &mut String) {
        h.push_str("<section class=\"panel\" aria-labelledby=\"summary\">\n<header><h2 id=\"summary\">Goals</h2><p>Each result links to its steps and screenshots.</p></header>\n<div class=\"scroll\"><table class=\"grid\">\n<thead><tr><th scope=\"col\">Goal</th>");
        for b in &self.browsers {
            match &b.persona {
                Some(p) => {
                    let _ = write!(
                        h,
                        "<th scope=\"col\">{}<span class=\"persona\">{}</span></th>",
                        engine_label(b.engine),
                        esc(&p.name)
                    );
                }
                None => {
                    let _ = write!(h, "<th scope=\"col\">{}</th>", engine_label(b.engine));
                }
            }
        }
        h.push_str("</tr></thead>\n<tbody>\n");
        for (i, goal) in self.goals.iter().enumerate() {
            let _ = write!(
                h,
                "<tr><th scope=\"row\"><span class=\"n\">{}</span><span class=\"goal-name\">{}</span>",
                i + 1,
                esc(goal)
            );
            for b in &self.browsers {
                if let Some(g) = b.goals.get(i).filter(|g| g.verdict != Verdict::Pass) {
                    let _ = write!(
                        h,
                        "<span class=\"why\"><span class=\"faint\">{}:</span> {}</span>",
                        esc(&lane_label(b)),
                        esc(&g.reason)
                    );
                }
            }
            h.push_str("</th>");
            for b in &self.browsers {
                match b.goals.get(i) {
                    Some(g) => {
                        let _ = write!(
                            h,
                            "<td><a href=\"#{id}\" aria-label=\"{goal} in {engine}: {word}\">{pill}</a> <span class=\"faint\">{steps} step{s}</span></td>",
                            id = goal_id(b, i),
                            goal = esc(goal),
                            engine = esc(&lane_label(b)),
                            word = Status::from(g.verdict).word(),
                            pill = Status::from(g.verdict).pill(None),
                            steps = g.steps.len(),
                            s = if g.steps.len() == 1 { "" } else { "s" }
                        );
                    }
                    None => {
                        let _ = write!(h, "<td>{}</td>", Status::Error.pill(None));
                    }
                }
            }
            h.push_str("</tr>\n");
        }
        h.push_str("</tbody>\n</table></div>\n</section>\n");
    }

    /// Who the agent played, when the plan had personas.
    fn personas_section(&self, h: &mut String) {
        let mut seen: Vec<&crate::Persona> = Vec::new();
        for p in self.browsers.iter().filter_map(|b| b.persona.as_ref()) {
            if !seen.iter().any(|s| s.id == p.id) {
                seen.push(p);
            }
        }
        if seen.is_empty() {
            return;
        }
        h.push_str("<section class=\"panel\" aria-labelledby=\"personas\">\n<header><h2 id=\"personas\">Personas</h2><p>Every goal ran once per browser and persona, each in a fresh browser session.</p></header>\n<dl class=\"rows personas\">\n");
        for p in seen {
            let _ = writeln!(
                h,
                "<div><dt>{}</dt><dd>{}</dd></div>",
                esc(&p.name),
                esc(&p.description)
            );
        }
        h.push_str("</dl>\n</section>\n");
    }

    fn changes_section(&self, h: &mut String) {
        let Some(c) = &self.changes else { return };
        let _ = write!(
            h,
            "<section class=\"panel\" aria-labelledby=\"changes\">\n<header><h2 id=\"changes\">Since the last run</h2><p>Compared with the run of {}.</p></header>\n",
            esc(&timestamp(&c.previous_started_at))
        );
        if c.is_empty() {
            h.push_str("<p class=\"pad\">No changes in verdicts or findings.</p>\n</section>\n");
            return;
        }
        h.push_str("<ul class=\"rows\">\n");
        for line in crate::history::describe(c) {
            let _ = writeln!(h, "<li>{}</li>", esc(&line));
        }
        h.push_str("</ul>\n</section>\n");
    }

    fn findings_section(&self, h: &mut String) {
        let rows = merged(self, false);
        if rows.is_empty() {
            return;
        }
        let _ = write!(
            h,
            "<section class=\"panel\" aria-labelledby=\"findings\">\n<header><h2 id=\"findings\">Findings</h2><p>Bugs the agent reported and problems the run detected on its own.</p></header>\n<ul class=\"rows\">\n"
        );
        for r in rows {
            let tag = match r.severity {
                Some(s) => format!("<span class=\"sev {0}\">{0}</span>", severity_label(s)),
                None => format!("<span class=\"tag\">{}</span>", kind_label(r.kind)),
            };
            let mut lanes: Vec<String> = r.seen.iter().map(|(b, _, _)| b.lane_id()).collect();
            lanes.sort();
            lanes.dedup();
            let where_ = if self.browsers.len() > 1 && lanes.len() == self.browsers.len() {
                let (b, gi, step) = r.seen[0];
                let all = if b.persona.is_some() {
                    "All browsers and personas"
                } else {
                    "All browsers"
                };
                format!(
                    "{all} · <a href=\"#{}\">goal {}</a>, step {}",
                    goal_id(b, gi),
                    gi + 1,
                    step + 1
                )
            } else {
                r.seen
                    .iter()
                    .map(|(b, gi, step)| {
                        format!(
                            "{} · <a href=\"#{}\">goal {}</a>, step {}",
                            esc(&lane_label(b)),
                            goal_id(b, *gi),
                            gi + 1,
                            step + 1
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            let _ = writeln!(
                h,
                "<li class=\"finding\">{tag}<span class=\"msg\">{}</span><span class=\"where\">{where_}</span></li>",
                esc(r.message)
            );
        }
        h.push_str("</ul>\n</section>\n");
    }

    /// Accessibility problems, each listed once with the browsers that saw it.
    fn accessibility_section(&self, h: &mut String) {
        let rows = merged(self, true);
        if rows.is_empty() {
            return;
        }
        h.push_str("<section class=\"panel\" aria-labelledby=\"a11y\">\n<header><h2 id=\"a11y\">Accessibility</h2><p>axe-core, WCAG 2.1 A and AA. Automated checks find some problems, not all.</p></header>\n<ul class=\"rows\">\n");
        for r in rows {
            let mut engines: Vec<&str> = Vec::new();
            for (b, _, _) in &r.seen {
                let e = engine_label(b.engine);
                if !engines.contains(&e) {
                    engines.push(e);
                }
            }
            let sev = r
                .severity
                .map(|s| format!("<span class=\"sev {0}\">{0}</span>", severity_label(s)))
                .unwrap_or_default();
            let _ = writeln!(
                h,
                "<li class=\"finding\">{sev}<span class=\"msg\">{}</span><span class=\"where\">{}</span></li>",
                esc(r.message),
                engines.join(", ")
            );
        }
        h.push_str("</ul>\n</section>\n");
    }
}

fn browser_section(h: &mut String, b: &BrowserResult, shots: &mut Shots) {
    let _ = write!(
        h,
        "<section class=\"browser\" aria-labelledby=\"{e}\">\n<h2 id=\"{e}\">{label}</h2>\n",
        e = b.lane_id(),
        label = esc(&lane_label(b))
    );
    if let Some(p) = &b.persona {
        let _ = writeln!(h, "<p class=\"persona-text\">{}</p>", esc(&p.description));
    }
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
        let _ = writeln!(h, "<p class=\"files\">{}</p>", files.join(" · "));
    }
    for (i, g) in b.goals.iter().enumerate() {
        goal_card(h, b, i, g, shots);
    }
    h.push_str("</section>\n");
}

fn goal_card(h: &mut String, b: &BrowserResult, i: usize, g: &GoalResult, shots: &mut Shots) {
    let _ = write!(
        h,
        "<article id=\"{id}\" class=\"goal\">\n<header>{pill}<h3><span class=\"faint\">Goal {n}</span> {goal}</h3></header>\n<p class=\"reason\">{reason}</p>\n",
        id = goal_id(b, i),
        pill = Status::from(g.verdict).pill(None),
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
            "<details{open}>\n<summary>{} step{}</summary>\n<ol class=\"steps\">\n",
            g.steps.len(),
            if g.steps.len() == 1 { "" } else { "s" }
        );
        for step in &g.steps {
            step_item(h, step, shots);
        }
        h.push_str("</ol>\n</details>\n");
    }
    h.push_str("</article>\n");
}

/// Screenshots embedded so far are capped: past the budget a report would
/// get slow to open, so later ones become links to the files next to it.
const EMBED_BUDGET: usize = 20 * 1024 * 1024;

struct Shots<'a> {
    run_dir: &'a Path,
    /// Bytes of PNG still allowed inline.
    left: usize,
}

impl<'a> Shots<'a> {
    fn new(run_dir: &'a Path, budget: usize) -> Self {
        Shots {
            run_dir,
            left: budget,
        }
    }

    fn write(&mut self, h: &mut String, rel: &str, step: u32) {
        // Only plain relative paths inside the run folder, as the run writes them.
        let safe = Path::new(rel)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
        if !safe {
            return;
        }
        let path = self.run_dir.join(rel);
        let Ok(size) = std::fs::metadata(&path).map(|m| m.len() as usize) else {
            return;
        };
        if size <= self.left {
            // An unreadable file is skipped, like a missing one; the budget is untouched.
            let Ok(png) = std::fs::read(&path) else {
                return;
            };
            self.left -= png.len().min(self.left);
            let _ = writeln!(
                h,
                "<details class=\"shot\"><summary>Screenshot</summary><img alt=\"Page before step {step}\" src=\"data:image/png;base64,{}\"></details>",
                base64(&png)
            );
            return;
        }
        // Keep the order readable: once one is linked, the rest are too.
        self.left = 0;
        let href = rel.replace('\\', "/");
        let _ = writeln!(
            h,
            "<p class=\"shot\"><a href=\"{}\">Screenshot</a> <span class=\"faint\">(not embedded: the report would get too large)</span></p>",
            esc(&href)
        );
    }
}

fn step_item(h: &mut String, s: &StepRecord, shots: &mut Shots) {
    let class = if !s.ok {
        " failed"
    } else if matches!(s.decision, testarena_ai::AgentDecision::Report { .. }) {
        " report"
    } else {
        ""
    };
    let _ = write!(
        h,
        "<li class=\"step{class}\"><span class=\"dot\">{n}</span><div>\n<p class=\"what\">{what}</p>\n<p class=\"where\">{title} · <span class=\"url\">{url}</span></p>\n",
        n = s.index + 1,
        what = esc(&describe(&s.decision)),
        title = esc(if s.title.is_empty() {
            "(untitled)"
        } else {
            &s.title
        }),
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
    if let Some(rel) = s.screenshot.as_deref() {
        shots.write(h, rel, s.index + 1);
    }
    h.push_str("</div></li>\n");
}

const LOGO: &str = r#"<svg width="18" height="18" viewBox="0 0 20 20" aria-hidden="true"><rect width="20" height="20" rx="5" fill="var(--accent)"/><path d="M5 6h10M10 6v9" stroke="var(--accent-fg)" stroke-width="2" stroke-linecap="round"/><circle cx="14.5" cy="13.5" r="1.75" fill="var(--accent-fg)"/></svg>"#;

/// Tokens mirror apps/desktop/src/styles/app.css (docs/DESIGN.md).
const CSS: &str = r#"
:root { --bg:#fff; --subtle:#f7f7f8; --surface:#fff; --line:#e4e4e7; --line-strong:#d4d4d8; --fg:#18181b; --muted:#52525b;
  --faint:#6b6b74; --accent:#1d5fd6; --accent-fg:#fff; --pass:#157046; --pass-bg:#e8f5ee; --fail:#c02626; --fail-bg:#fdeceb;
  --warn:#8f5400; --warn-bg:#fdf3e1; }
@media (prefers-color-scheme: dark) { :root { --bg:#0b0c0e; --subtle:#111214; --surface:#16171a; --line:#26282d;
  --line-strong:#34363c; --fg:#ededef; --muted:#b4b4bc; --faint:#8f8f99; --accent:#4c8dff; --accent-fg:#06122a; --pass:#3fcf8e;
  --pass-bg:#0f2a1d; --fail:#ff6b6b; --fail-bg:#331414; --warn:#f5b544; --warn-bg:#2e2210; } }
* { box-sizing:border-box; }
body { margin:0; background:var(--bg); color:var(--fg); font:13px/20px -apple-system,BlinkMacSystemFont,"Segoe UI",system-ui,sans-serif;
  font-variant-numeric:tabular-nums; -webkit-font-smoothing:antialiased; }
.wrap { max-width:1120px; margin:0 auto; padding:0 24px; }
a { color:var(--accent); text-underline-offset:2px; } a:focus-visible, summary:focus-visible { outline:2px solid var(--accent); outline-offset:2px; border-radius:2px; }
code, .url, .kind { font-family:ui-monospace,"SF Mono","Cascadia Code",Menlo,Consolas,monospace; font-size:12px; }
.top { background:var(--subtle); border-bottom:1px solid var(--line); padding:24px 0 20px; }
.brand { display:flex; align-items:center; gap:8px; margin:0 0 12px; font-size:12px; font-weight:600; color:var(--muted); }
h1 { margin:0; font-size:20px; line-height:28px; font-weight:600; letter-spacing:-.01em; }
.site { margin:2px 0 12px; color:var(--faint); font-family:ui-monospace,Menlo,Consolas,monospace; font-size:12px; }
.overall { margin:0 0 16px; }
.stats { display:grid; grid-template-columns:repeat(auto-fit,minmax(150px,1fr)); gap:12px 24px; margin:0; }
.stats dt { font-size:11px; line-height:16px; font-weight:500; letter-spacing:.04em; text-transform:uppercase; color:var(--faint); }
.stats dd { margin:2px 0 0; font-size:14px; font-weight:600; overflow-wrap:anywhere; }
main.wrap { padding-top:20px; padding-bottom:8px; }
.panel { background:var(--surface); border:1px solid var(--line); border-radius:8px; margin:0 0 20px; overflow:hidden; }
.panel > header { padding:10px 16px; border-bottom:1px solid var(--line); }
.panel h2 { margin:0; font-size:13px; font-weight:600; } .panel > header p { margin:0; font-size:12px; color:var(--faint); }
.pad { margin:0; padding:12px 16px; color:var(--muted); }
.scroll { overflow-x:auto; }
table.grid { border-collapse:collapse; width:100%; }
.grid th, .grid td { text-align:left; vertical-align:top; padding:10px 12px; border-top:1px solid var(--line); }
.grid thead th { border-top:0; background:var(--subtle); font-size:11px; font-weight:500; letter-spacing:.04em; text-transform:uppercase; color:var(--faint); padding:8px 12px; }
.grid tbody th { font-weight:400; padding-left:16px; } .grid td { width:150px; white-space:nowrap; }
.grid .n { display:inline-block; width:20px; color:var(--faint); font-size:12px; } .goal-name { font-weight:500; }
.grid thead .persona { display:block; text-transform:none; letter-spacing:0; font-weight:600; color:var(--muted); }
.persona-text { margin:-4px 0 12px; color:var(--muted); max-width:80ch; }
dl.personas { margin:0; } dl.personas > div { display:grid; grid-template-columns:200px 1fr; gap:16px; padding:10px 16px; border-top:1px solid var(--line); }
dl.personas > div:first-child { border-top:0; } dl.personas dt { font-weight:600; } dl.personas dd { margin:0; color:var(--muted); }
.why { display:block; margin-left:20px; color:var(--muted); font-size:12px; }
.grid a { text-decoration:none; }
.pill { display:inline-flex; align-items:center; gap:6px; height:24px; padding:0 8px; border-radius:4px; font-size:12px; font-weight:500; white-space:nowrap; }
.pill.pass { color:var(--pass); background:var(--pass-bg); } .pill.fail, .pill.error { color:var(--fail); background:var(--fail-bg); }
.pill.blocked { color:var(--warn); background:var(--warn-bg); }
.ic { width:14px; height:14px; fill:none; stroke:currentColor; stroke-width:2; stroke-linecap:round; stroke-linejoin:round; flex:none; }
.faint { color:var(--faint); }
ul.rows { list-style:none; margin:0; padding:0; } ul.rows > li { padding:10px 16px; border-top:1px solid var(--line); } ul.rows > li:first-child { border-top:0; }
.finding { display:flex; gap:12px; align-items:baseline; flex-wrap:wrap; } .finding .msg { flex:1 1 320px; overflow-wrap:anywhere; }
.finding .where { color:var(--faint); font-size:12px; }
.sev, .tag { display:inline-block; min-width:72px; padding:0 6px; border-radius:4px; font-size:11px; line-height:20px; font-weight:600; }
.sev { text-transform:uppercase; letter-spacing:.04em; } .sev.high { color:var(--fail); background:var(--fail-bg); }
.sev.medium { color:var(--warn); background:var(--warn-bg); } .sev.low { color:var(--muted); background:var(--subtle); }
.tag { color:var(--muted); background:var(--subtle); border:1px solid var(--line); font-weight:500; }
.banner { margin:0 0 16px; padding:10px 12px; border-radius:8px; border:1px solid; }
.banner.error { color:var(--fail); background:var(--fail-bg); border-color:color-mix(in srgb, var(--fail) 30%, transparent); }
.browser > h2 { font-size:16px; line-height:24px; font-weight:600; margin:28px 0 10px; }
.files { color:var(--muted); margin:-4px 0 10px; }
.goal { background:var(--surface); border:1px solid var(--line); border-radius:8px; padding:12px 16px; margin:0 0 12px; scroll-margin-top:16px; }
.goal:target { border-color:var(--accent); box-shadow:0 0 0 1px var(--accent); }
.goal > header { display:flex; align-items:center; gap:10px; } .goal h3 { margin:0; font-size:14px; font-weight:600; }
.reason { margin:6px 0 4px; color:var(--muted); }
summary { cursor:pointer; color:var(--muted); font-weight:500; width:max-content; }
ol.steps { list-style:none; margin:10px 0 0; padding:0; position:relative; }
ol.steps::before { content:""; position:absolute; left:11px; top:12px; bottom:12px; width:1px; background:var(--line); }
.step { display:flex; gap:12px; margin:0 0 12px; position:relative; } .step p { margin:0; }
.step .dot { flex:none; width:24px; height:24px; border-radius:50%; border:1px solid var(--line-strong); background:var(--bg);
  display:flex; align-items:center; justify-content:center; font-size:11px; font-weight:600; color:var(--muted); position:relative; }
.step.failed .dot, .step.failed .what { color:var(--fail); border-color:var(--fail); }
.step.report .dot { color:var(--warn); border-color:var(--warn); }
.step > div { min-width:0; flex:1; } .what { font-weight:500; overflow-wrap:anywhere; }
.step .where { color:var(--faint); font-size:12px; } .url { overflow-wrap:anywhere; }
.error-text { color:var(--fail); }
.events { margin:4px 0; padding-left:18px; font-size:12px; color:var(--muted); } .kind { color:var(--faint); }
.shot summary { font-size:12px; margin-top:4px; }
.shot img { display:block; max-width:100%; margin-top:6px; border:1px solid var(--line); border-radius:6px; }
footer { color:var(--faint); font-size:12px; padding-top:16px; padding-bottom:32px; }
@media print { .top { background:none; } .panel, .goal { break-inside:avoid; } details > summary { list-style:none; } a { color:inherit; } }
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Finding;
    use crate::plan::Plan;

    fn browser(engine: Engine, message: &str) -> BrowserResult {
        BrowserResult {
            engine,
            persona: None,
            viewport: testarena_driver::Viewport::DESKTOP,
            video: None,
            trace: None,
            goals: vec![GoalResult {
                findings: vec![Finding {
                    kind: FindingKind::Bug,
                    step: 2,
                    message: message.into(),
                    severity: Some(Severity::High),
                }],
                ..GoalResult::not_run("Pay", Verdict::Fail, "total is wrong")
            }],
            error: None,
        }
    }

    #[test]
    fn the_same_finding_in_every_browser_is_listed_once() {
        let plan = Plan::from_yaml("name: t\nbase_url: http://x/\ngoals: [Pay]\n").unwrap();
        let r = RunReport::new(
            &plan,
            "m",
            "t".into(),
            75.0,
            vec![
                browser(Engine::Chromium, "Total shows $0"),
                browser(Engine::Firefox, "Total shows $0"),
            ],
        );
        let html = r.to_html(Path::new("/nonexistent"));
        assert_eq!(html.matches("Total shows $0").count(), 1);
        assert!(html.contains("All browsers · <a href=\"#chromium-goal-1\">goal 1</a>, step 3"));
        assert!(html.contains("<span class=\"sev high\">high</span>"));
        assert!(html.contains("2 of 2 goal results did not pass"));
        assert!(html.contains("<dd>1 min 15 s</dd>"));
    }

    #[test]
    fn a_finding_in_one_browser_names_it() {
        let plan = Plan::from_yaml("name: t\nbase_url: http://x/\ngoals: [Pay]\n").unwrap();
        let r = RunReport::new(
            &plan,
            "m",
            "t".into(),
            1.0,
            vec![
                browser(Engine::Chromium, "Only in Chromium"),
                browser(Engine::Webkit, "Only in WebKit"),
            ],
        );
        let html = r.to_html(Path::new("/nonexistent"));
        assert!(html.contains("WebKit · <a href=\"#webkit-goal-1\">goal 1</a>, step 3"));
        assert!(!html.contains("All browsers"));
    }

    #[test]
    fn screenshots_past_the_budget_become_links() {
        let dir = std::env::temp_dir().join(format!("ta-shots-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("chromium")).unwrap();
        std::fs::write(dir.join("chromium/a.png"), [1u8; 10]).unwrap();
        std::fs::write(dir.join("chromium/b.png"), [2u8; 10]).unwrap();
        let mut shots = Shots::new(&dir, 15);
        let mut h = String::new();
        shots.write(&mut h, "chromium/a.png", 1);
        shots.write(&mut h, "chromium/b.png", 2);
        shots.write(&mut h, "chromium/a.png", 3);
        shots.write(&mut h, "../secret.png", 4);
        shots.write(&mut h, "chromium/missing.png", 5);
        assert_eq!(h.matches("data:image/png;base64,").count(), 1);
        assert_eq!(h.matches("<a href=\"chromium/").count(), 2);
        assert!(!h.contains("secret"));
        assert!(!h.contains("missing"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_finding_seen_twice_in_one_of_two_browsers_is_not_in_all_browsers() {
        let plan = Plan::from_yaml("name: t\nbase_url: http://x/\ngoals: [Pay, Ship]\n").unwrap();
        let mut chromium = browser(Engine::Chromium, "Total shows $0");
        let again = chromium.goals[0].clone();
        chromium.goals.push(again);
        let mut firefox = browser(Engine::Firefox, "something else");
        let other = firefox.goals[0].clone();
        firefox.goals.push(other);
        let html = RunReport::new(&plan, "m", "t".into(), 1.0, vec![chromium, firefox])
            .to_html(Path::new("/nonexistent"));
        let row = html.lines().find(|l| l.contains("Total shows $0")).unwrap();
        assert!(!row.contains("All browsers"), "{row}");
        assert!(row.contains("Chromium · <a href=\"#chromium-goal-2\">goal 2</a>"));
    }

    #[test]
    fn persona_lanes_get_columns_anchors_and_a_personas_panel() {
        let plan = Plan::from_yaml(
            "name: t\nbase_url: http://x/\ngoals: [Pay]\npersonas:\n  - impatient\n  - name: Tricky <b>user</b>\n    description: Types \"<script>\" everywhere.\n",
        )
        .unwrap();
        let lanes: Vec<BrowserResult> = plan
            .personas
            .iter()
            .map(|p| BrowserResult {
                persona: Some(p.clone()),
                ..browser(Engine::Chromium, "Total shows $0")
            })
            .collect();
        let html =
            RunReport::new(&plan, "m", "t".into(), 1.0, lanes).to_html(Path::new("/nonexistent"));
        assert!(html.contains(
            "<th scope=\"col\">Chromium<span class=\"persona\">Impatient user</span></th>"
        ));
        assert!(html.contains("<h2 id=\"personas\">Personas</h2>"));
        assert!(html.contains("<dt>Tricky &lt;b&gt;user&lt;/b&gt;</dt><dd>Types &quot;&lt;script&gt;&quot; everywhere.</dd>"));
        assert!(!html.contains("<script>"));
        assert!(html.contains("<article id=\"chromium-impatient-goal-1\" class=\"goal\">"));
        assert!(html.contains("<article id=\"chromium-tricky-b-user-b-goal-1\" class=\"goal\">"));
        assert!(html.contains("aria-label=\"Pay in Chromium · Impatient user: Fail\""));
        assert!(
            html.contains("All browsers and personas · <a href=\"#chromium-impatient-goal-1\">")
        );
        assert!(html
            .contains("<dt>Personas</dt><dd>Impatient user, Tricky &lt;b&gt;user&lt;/b&gt;</dd>"));
        assert!(html.contains("<dt>Browsers</dt><dd>Chromium</dd>"));
        assert!(html.contains("2 of 2 goal results did not pass"));
    }

    #[test]
    fn durations_read_naturally() {
        assert_eq!(duration_label(4.4), "4 s");
        assert_eq!(duration_label(75.0), "1 min 15 s");
        assert_eq!(duration_label(3725.0), "1 h 02 min");
    }
}
