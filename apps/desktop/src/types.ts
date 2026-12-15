// Mirrors of the Rust types the commands return (testarena-core and
// apps/desktop/src-tauri/src/commands.rs). Keep in sync.

export type Verdict = "pass" | "fail" | "blocked";
export type Engine = "chromium" | "firefox" | "webkit";
export type Severity = "low" | "medium" | "high";

export interface Plan {
  name: string;
  base_url: string;
  browsers: Engine[];
  model: string | null;
  mode: "goals" | "explore";
  viewport: { width: number; height: number; mobile: boolean };
  budget: { max_steps: number; max_cost_usd: number | null };
  allowed_origins: string[];
  secrets: string[];
  goals: string[];
  max_model_calls: number;
  /** Rough estimate in US dollars if every step is used; null when the model has no known price. */
  estimated_max_cost_usd: number | null;
}

export type FindingKind = "bug" | "page_error" | "http_error" | "blocked_navigation" | "accessibility";

export interface Finding {
  kind: FindingKind;
  step: number;
  message: string;
  severity?: Severity;
}

export type Action =
  | { type: "click"; element: string }
  | { type: "fill"; element: string; value: string }
  | { type: "press"; key: string }
  | { type: "navigate"; url: string }
  | { type: "scroll"; dy: number }
  | { type: "wait"; ms: number };

export type Decision =
  | { decision: "act"; action: Action; reason: string }
  | { decision: "report"; bug: string; severity: Severity }
  | { decision: "finish"; verdict: Verdict; reason: string };

export interface Step {
  index: number;
  url: string;
  title: string;
  screenshot: string | null;
  decision: Decision;
  ok: boolean;
  error: string | null;
  events: unknown[];
  locator?: string;
}

export interface GoalResult {
  goal: string;
  verdict: Verdict;
  reason: string;
  steps: Step[];
  findings: Finding[];
}

export interface BrowserResult {
  engine: Engine;
  viewport: { width: number; height: number; mobile: boolean };
  video?: string;
  trace?: string;
  goals: GoalResult[];
  error: string | null;
}

export interface Changes {
  previous_started_at: string;
  verdicts: { engine: Engine; goal: string; before: Verdict | null; after: Verdict }[];
  new_findings: { engine: Engine; message: string }[];
  gone_findings: { engine: Engine; message: string }[];
}

export interface RunReport {
  version: number;
  plan: string;
  base_url: string;
  model: string;
  started_at: string;
  duration_secs: number;
  passed: boolean;
  goals: string[];
  browsers: BrowserResult[];
  usage: { calls: number; input_tokens: number; output_tokens: number };
  /** Estimated US dollars; null when the model has no known price. */
  cost_usd: number | null;
  /** Differences from the previous run of the same plan. */
  changes?: Changes;
}

export interface RunOutcome {
  report: RunReport;
  run_dir: string;
  report_path: string;
}

export interface RunRow {
  id: number;
  plan: string;
  base_url: string;
  started_at: string;
  passed: boolean;
  model: string;
  cost_usd: number | null;
  run_dir: string;
}

export interface AppInfo {
  version: string;
  node: string | null;
  sidecar: string | null;
}

export interface RunRequest {
  headed?: boolean;
  browsers?: Engine[];
  viewport?: string;
  video?: boolean;
  trace?: boolean;
}

export interface RunStarted {
  run_dir: string;
  browsers: Engine[];
  goals: string[];
}

export type Progress =
  | { type: "browser_started"; engine: Engine }
  | { type: "goal_started"; engine: Engine; goal_index: number; goal: string }
  | {
      type: "step";
      engine: Engine;
      goal_index: number;
      step: number;
      url: string;
      title: string;
      screenshot: string | null;
      summary: string;
      ok: boolean;
    }
  | { type: "goal_finished"; engine: Engine; goal_index: number; verdict: Verdict; reason: string }
  | { type: "browser_finished"; engine: Engine; error: string | null };
