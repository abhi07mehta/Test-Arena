import { useEffect, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type { Finding, Plan, RunOutcome, Verdict } from "./types";

type State =
  | { kind: "empty" }
  | { kind: "ready"; path: string; plan: Plan }
  | { kind: "running"; path: string; plan: Plan; since: number }
  | { kind: "done"; path: string; plan: Plan; outcome: RunOutcome };

const VERDICT_LABEL: Record<Verdict, string> = { pass: "Pass", fail: "Fail", blocked: "Blocked" };
const FINDING_LABEL: Record<Finding["kind"], string> = {
  bug: "Bug",
  page_error: "Page error",
  http_error: "Server error",
  blocked_navigation: "Blocked navigation",
  accessibility: "Accessibility",
};

export function App() {
  const [state, setState] = useState<State>({ kind: "empty" });
  const [error, setError] = useState<string | null>(null);
  const [headed, setHeaded] = useState(false);

  async function choosePlan() {
    setError(null);
    const picked = await open({
      title: "Open a test plan",
      multiple: false,
      directory: false,
      filters: [{ name: "Test-Arena plan", extensions: ["yaml", "yml"] }],
    });
    if (typeof picked !== "string") return;
    try {
      const plan = await invoke<Plan>("load_plan", { path: picked });
      setState({ kind: "ready", path: picked, plan });
    } catch (e) {
      setError(String(e));
    }
  }

  async function run() {
    if (state.kind === "empty" || state.kind === "running") return;
    const { path, plan } = state;
    setError(null);
    setState({ kind: "running", path, plan, since: Date.now() });
    try {
      const outcome = await invoke<RunOutcome>("run_plan", { path, headed });
      setState({ kind: "done", path, plan, outcome });
    } catch (e) {
      setError(String(e));
      setState({ kind: "ready", path, plan });
    }
  }

  return (
    <div className="app">
      <header className="topbar">
        <span className="brand">Test-Arena</span>
        {state.kind !== "empty" && (
          <button type="button" onClick={choosePlan} disabled={state.kind === "running"}>
            Open another plan…
          </button>
        )}
      </header>
      <main>
        {!isTauri() && (
          <p className="notice">This is the desktop UI running outside the Test-Arena app; commands are unavailable.</p>
        )}
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        {state.kind === "empty" ? (
          <section className="empty">
            <h1>Test a web app in every browser</h1>
            <p>
              Open a plan file (YAML) to run it. Create one with <code>test-arena init</code> or start from{" "}
              <code>examples/plans/</code>.
            </p>
            <button type="button" className="primary" onClick={choosePlan}>
              Open plan…
            </button>
          </section>
        ) : (
          <>
            <PlanCard plan={state.plan} path={state.path} />
            <div className="actions">
              <button type="button" className="primary" onClick={run} disabled={state.kind === "running"}>
                {state.kind === "done" ? "Run again" : "Run"}
              </button>
              <label className="check">
                <input
                  type="checkbox"
                  checked={headed}
                  onChange={(e) => setHeaded(e.target.checked)}
                  disabled={state.kind === "running"}
                />
                Show browser windows
              </label>
              {state.kind === "running" && <Elapsed since={state.since} browsers={state.plan.browsers} />}
            </div>
            {state.kind === "done" && <Results outcome={state.outcome} />}
          </>
        )}
      </main>
    </div>
  );
}

function PlanCard({ plan, path }: { plan: Plan; path: string }) {
  return (
    <section className="card" aria-labelledby="plan-name">
      <p className="eyebrow">{plan.mode === "explore" ? "Exploration plan" : "Plan"}</p>
      <h1 id="plan-name">{plan.name}</h1>
      <dl className="meta">
        <div>
          <dt>Site</dt>
          <dd>{plan.base_url}</dd>
        </div>
        <div>
          <dt>Browsers</dt>
          <dd>{plan.browsers.join(", ")}</dd>
        </div>
        <div>
          <dt>Model</dt>
          <dd>{plan.model ?? "not set"}</dd>
        </div>
        <div>
          <dt>Step budget</dt>
          <dd>{plan.budget.max_steps}</dd>
        </div>
        <div>
          <dt>Model cost</dt>
          <dd>{planCostLabel(plan)}</dd>
        </div>
      </dl>
      <h2>{plan.mode === "explore" ? "Focus areas" : "Goals"}</h2>
      <ol className="goals">
        {plan.goals.map((g, i) => (
          <li key={i}>{g}</li>
        ))}
      </ol>
      <p className="path">{path}</p>
    </section>
  );
}

function Elapsed({ since, browsers }: { since: number; browsers: string[] }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, []);
  return (
    <p className="running" role="status">
      Testing in {browsers.join(", ")}… {Math.floor((now - since) / 1000)} s
    </p>
  );
}

function Results({ outcome }: { outcome: RunOutcome }) {
  const { report, report_path } = outcome;
  const all = report.browsers.flatMap((b) =>
    b.goals.flatMap((g, i) => g.findings.map((f) => ({ engine: b.engine, goal: i + 1, f }))),
  );
  // Accessibility problems can be many; the full report lists them.
  const a11y = all.filter(({ f }) => f.kind === "accessibility").length;
  const findings = all.filter(({ f }) => f.kind !== "accessibility");
  const errors = report.browsers.filter((b) => b.error);
  return (
    <section className="card" aria-labelledby="results">
      <div className="results-head">
        <h2 id="results">Results</h2>
        <span className={`overall ${report.passed ? "pass" : "fail"}`}>
          {report.passed ? "All goals passed" : "Some goals did not pass"}
        </span>
        <span className="muted">{Math.round(report.duration_secs)} s</span>
        <span
          className="muted"
          title={`${report.usage.input_tokens} input / ${report.usage.output_tokens} output tokens`}
        >
          {report.usage.calls} model call(s){costLabel(report.cost_usd)}
        </span>
        {report.changes && <span className="muted">{changesLabel(report.changes)}</span>}
        <button type="button" onClick={() => invoke("open_report", { path: report_path })}>
          Open full report
        </button>
      </div>
      <table className="grid">
        <thead>
          <tr>
            <th scope="col">Goal</th>
            {report.browsers.map((b) => (
              <th scope="col" key={b.engine}>
                {b.engine}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {report.goals.map((goal, i) => (
            <tr key={i}>
              <th scope="row">
                {goal}
                {report.browsers.map((b) =>
                  b.goals[i] && b.goals[i].verdict !== "pass" ? (
                    <span className="reason" key={b.engine}>
                      {b.engine}: {b.goals[i].reason}
                    </span>
                  ) : null,
                )}
              </th>
              {report.browsers.map((b) => {
                const g = b.goals[i];
                return (
                  <td key={b.engine}>
                    {g ? (
                      <span className={`badge ${g.verdict}`}>{VERDICT_LABEL[g.verdict]}</span>
                    ) : (
                      <span className="badge fail">Error</span>
                    )}
                  </td>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
      {(findings.length > 0 || errors.length > 0 || a11y > 0) && (
        <>
          <h3>Findings</h3>
          <ul className="findings">
            {errors.map((b) => (
              <li key={b.engine}>
                <strong>{b.engine}</strong> error: {b.error}
              </li>
            ))}
            {a11y > 0 && (
              <li>
                <span className="kind">accessibility</span> {a11y} problem(s); see the full report
              </li>
            )}
            {findings.map(({ engine, goal, f }, i) => (
              <li key={i}>
                <strong>{engine}</strong> <span className="muted">goal {goal}</span>{" "}
                <span className="kind">{FINDING_LABEL[f.kind]}</span>
                {f.severity && <span className="sev">{f.severity}</span>} {f.message}
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}

/** " · ≈ $0.12", or nothing when the model has no known price. */
function costLabel(cost: number | null): string {
  if (cost === null) return "";
  if (cost > 0 && cost < 0.01) return " · < $0.01";
  return ` · ≈ $${cost.toFixed(2)}`;
}

/** "2 changes since the last run", or "no changes since the last run". */
function changesLabel(c: NonNullable<RunOutcome["report"]["changes"]>): string {
  const n = c.verdicts.length + c.new_findings.length + c.gone_findings.length;
  return n === 0 ? "no changes since the last run" : `${n} change(s) since the last run`;
}

/** "about $0.80 if every step is used (stops at $0.50)", "free (…)" or "unknown". */
function planCostLabel(plan: Plan): string {
  const cap = plan.budget.max_cost_usd;
  const stop = cap === null ? "" : ` (stops at $${cap.toFixed(2)})`;
  if (plan.estimated_max_cost_usd === null) return `unknown${stop}`;
  if (plan.estimated_max_cost_usd === 0) return "free (local or scripted model)";
  return `about $${plan.estimated_max_cost_usd.toFixed(2)} if every step is used${stop}`;
}
