// Mirrors of the Rust types the commands return (testarena-core).

export type Verdict = "pass" | "fail" | "blocked";
export type Engine = "chromium" | "firefox" | "webkit";

export interface Plan {
  name: string;
  base_url: string;
  browsers: Engine[];
  model: string | null;
  mode: "goals" | "explore";
  budget: { max_steps: number; max_cost_usd: number | null };
  allowed_origins: string[];
  secrets: string[];
  goals: string[];
  max_model_calls: number;
  /** Rough estimate in US dollars if every step is used; null when the model has no known price. */
  estimated_max_cost_usd: number | null;
}

export interface Finding {
  kind: "bug" | "page_error" | "http_error" | "blocked_navigation" | "accessibility";
  step: number;
  message: string;
  severity?: "low" | "medium" | "high";
}

export interface GoalResult {
  goal: string;
  verdict: Verdict;
  reason: string;
  steps: unknown[];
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
  changes?: {
    previous_started_at: string;
    verdicts: { engine: Engine; goal: string; before: Verdict | null; after: Verdict }[];
    new_findings: { engine: Engine; message: string }[];
    gone_findings: { engine: Engine; message: string }[];
  };
}

export interface RunOutcome {
  report: RunReport;
  report_path: string;
}
