// Live state of a running plan, built from run-progress events.
import type { Engine, Progress, RunStarted, Verdict } from "../types";

export interface LiveStep {
  goalIndex: number;
  step: number;
  summary: string;
  url: string;
  title: string;
  screenshot: string | null;
  ok: boolean;
}

export type LaneStatus = "waiting" | "running" | "done" | "error";

export interface Lane {
  engine: Engine;
  status: LaneStatus;
  goalIndex: number | null;
  verdicts: (Verdict | null)[];
  reasons: (string | null)[];
  steps: LiveStep[];
  error: string | null;
}

export interface LiveRun {
  runDir: string | null;
  goals: string[];
  lanes: Lane[];
  startedAt: number;
}

/** Steps kept per browser for the live log. */
export const KEEP_STEPS = 50;

export function startLive(browsers: Engine[], goals: string[], now = Date.now()): LiveRun {
  return {
    runDir: null,
    goals,
    startedAt: now,
    lanes: browsers.map((engine) => ({
      engine,
      status: "waiting",
      goalIndex: null,
      verdicts: goals.map(() => null),
      reasons: goals.map(() => null),
      steps: [],
      error: null,
    })),
  };
}

export function applyStarted(live: LiveRun, s: RunStarted): LiveRun {
  // The run may use fewer browsers than the plan (run options).
  const fresh = startLive(s.browsers, s.goals, live.startedAt);
  return { ...fresh, runDir: s.run_dir };
}

export function applyProgress(live: LiveRun, p: Progress): LiveRun {
  const lanes = live.lanes.map((lane) => {
    if (lane.engine !== p.engine) return lane;
    switch (p.type) {
      case "browser_started":
        return { ...lane, status: "running" as const };
      case "goal_started":
        return { ...lane, status: "running" as const, goalIndex: p.goal_index };
      case "step": {
        const step: LiveStep = {
          goalIndex: p.goal_index,
          step: p.step,
          summary: p.summary,
          url: p.url,
          title: p.title,
          screenshot: p.screenshot,
          ok: p.ok,
        };
        return { ...lane, goalIndex: p.goal_index, steps: [...lane.steps, step].slice(-KEEP_STEPS) };
      }
      case "goal_finished": {
        // Not a goal of this plan: ignore rather than grow the arrays past the total.
        if (p.goal_index < 0 || p.goal_index >= live.goals.length) return lane;
        const verdicts = [...lane.verdicts];
        const reasons = [...lane.reasons];
        verdicts[p.goal_index] = p.verdict;
        reasons[p.goal_index] = p.reason;
        // Nothing is in progress until the next goal starts (blocked goals never do).
        return { ...lane, verdicts, reasons, goalIndex: null };
      }
      case "browser_finished":
        return { ...lane, status: p.error ? ("error" as const) : ("done" as const), error: p.error, goalIndex: null };
    }
  });
  return { ...live, lanes };
}

/** Goals finished over all browsers, for the progress bar. */
export function completion(live: LiveRun): { done: number; total: number } {
  const total = live.lanes.length * live.goals.length;
  const done = live.lanes.reduce((n, l) => n + l.verdicts.filter((v) => v !== null).length, 0);
  return { done, total };
}
