import type { Action, Decision, Engine, FindingKind, Plan, Severity, Verdict } from "../types";

export const ENGINE_LABEL: Record<Engine, string> = {
  chromium: "Chromium",
  firefox: "Firefox",
  webkit: "WebKit",
};

export const VERDICT_LABEL: Record<Verdict, string> = { pass: "Pass", fail: "Fail", blocked: "Blocked" };

export const FINDING_LABEL: Record<FindingKind, string> = {
  bug: "Bug",
  page_error: "Page error",
  http_error: "Server error",
  blocked_navigation: "Blocked navigation",
  accessibility: "Accessibility",
};

export const SEVERITY_ORDER: Record<Severity, number> = { high: 0, medium: 1, low: 2 };

/** "≈ $0.12", "< $0.01", "free" (0) or "—" (unknown). */
export function money(usd: number | null | undefined): string {
  if (usd === null || usd === undefined) return "—";
  if (usd === 0) return "free";
  if (usd < 0.01) return "< $0.01";
  return `≈ $${usd.toFixed(2)}`;
}

/** "42 s", "3 min 05 s", "1 h 02 min". */
export function duration(secs: number): string {
  const s = Math.max(0, Math.round(secs));
  if (s < 60) return `${s} s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m} min ${String(s % 60).padStart(2, "0")} s`;
  return `${Math.floor(m / 60)} h ${String(m % 60).padStart(2, "0")} min`;
}

/** "just now", "5 min ago", "3 h ago", "2 days ago", or a date. */
export function ago(iso: string, now: Date = new Date()): string {
  const t = Date.parse(iso);
  if (Number.isNaN(t)) return iso;
  const s = Math.round((now.getTime() - t) / 1000);
  if (s < 45) return "just now";
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} h ago`;
  if (s < 7 * 86400) {
    const d = Math.round(s / 86400);
    return d === 1 ? "yesterday" : `${d} days ago`;
  }
  return new Date(t).toISOString().slice(0, 10);
}

export function dateTime(iso: string): string {
  const t = Date.parse(iso);
  if (Number.isNaN(t)) return iso;
  return new Date(t).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

/** Plan cost line: "about $0.80 if every step is used · stops at $0.50". */
export function planCost(plan: Plan): string {
  const cap = plan.budget.max_cost_usd;
  const stop = cap === null ? "" : ` · stops at $${cap.toFixed(2)}`;
  if (plan.estimated_max_cost_usd === null) return `unknown${stop}`;
  if (plan.estimated_max_cost_usd === 0) return "free (local or scripted model)";
  return `about $${plan.estimated_max_cost_usd.toFixed(2)} if every step is used${stop}`;
}

export function viewportLabel(v: { width: number; height: number; mobile: boolean }): string {
  return `${v.width}×${v.height}${v.mobile ? " mobile" : ""}`;
}

function actionLabel(a: Action): string {
  switch (a.type) {
    case "click":
      return `Click ${a.element}`;
    case "fill":
      return `Fill ${a.element} with “${a.value}”`;
    case "press":
      return `Press ${a.key}`;
    case "navigate":
      return `Go to ${a.url}`;
    case "scroll":
      return `Scroll ${a.dy}px`;
    case "wait":
      return `Wait ${a.ms} ms`;
  }
}

/** The step's decision as a short title and its reason. */
export function describe(d: Decision): { title: string; detail: string } {
  switch (d.decision) {
    case "act":
      return { title: actionLabel(d.action), detail: d.reason };
    case "report":
      return { title: `Reported a ${d.severity} bug`, detail: d.bug };
    case "finish":
      return { title: `Finished: ${VERDICT_LABEL[d.verdict]}`, detail: d.reason };
  }
}

/** Last path segment, for compact plan labels. */
export function basename(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

export function plural(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}
