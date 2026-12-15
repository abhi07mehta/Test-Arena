import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { BrowserResult, Plan, RunOutcome, RunReport } from "../types";
import { toRequest } from "./PlanScreen";
import { allFindings, overallLabel, Results } from "./Results";

vi.mock("../lib/api", () => ({
  api: { openReport: vi.fn(), readScreenshot: vi.fn(() => Promise.resolve("data:image/png;base64,")) },
}));

afterEach(cleanup);

function browser(engine: BrowserResult["engine"], second: "pass" | "fail" | "blocked"): BrowserResult {
  return {
    engine,
    viewport: { width: 1280, height: 800, mobile: false },
    error: null,
    goals: [
      { goal: "Sign in", verdict: "pass", reason: "signed in", steps: [], findings: [] },
      {
        goal: "Check out",
        verdict: second,
        reason: second === "pass" ? "ok" : "total is wrong",
        steps: [
          {
            index: 0,
            url: "http://shop.test/cart",
            title: "Cart",
            screenshot: `${engine}/g02-s01.png`,
            decision: { decision: "report", bug: "Total ignores quantity", severity: "high" },
            ok: true,
            error: null,
            events: [],
          },
        ],
        findings: [
          { kind: "bug", step: 0, message: "Total ignores quantity", severity: "high" },
          ...(engine === "webkit" ? [{ kind: "page_error" as const, step: 0, message: "TypeError: x is null" }] : []),
        ],
      },
    ],
  };
}

function outcome(): RunOutcome {
  const report: RunReport = {
    version: 1,
    plan: "Shop",
    base_url: "http://shop.test",
    model: "scripted/x.json",
    started_at: "2026-12-15T10:00:00Z",
    duration_secs: 42,
    passed: false,
    goals: ["Sign in", "Check out"],
    browsers: [browser("chromium", "fail"), browser("webkit", "blocked")],
    usage: { calls: 6, input_tokens: 0, output_tokens: 0 },
    cost_usd: 0,
  };
  return { report, run_dir: "/runs/1", report_path: "/runs/1/report.html" };
}

describe("allFindings", () => {
  it("merges the same finding across browsers and puts severe ones first", () => {
    const rows = allFindings(outcome().report);
    expect(rows.map((r) => [r.finding.message, r.engines])).toEqual([
      ["Total ignores quantity", ["chromium", "webkit"]],
      ["TypeError: x is null", ["webkit"]],
    ]);
  });
});

describe("overallLabel", () => {
  it("counts goal results that did not pass", () => {
    expect(overallLabel(outcome().report)).toBe("2 of 4 goal results did not pass");
  });
});

describe("Results", () => {
  it("shows an empty state with a run button before the first run", () => {
    const onRun = vi.fn();
    render(<Results outcome={null} onRun={onRun} />);
    fireEvent.click(screen.getByRole("button", { name: "Run the plan" }));
    expect(onRun).toHaveBeenCalled();
  });

  it("shows the verdict grid, merged findings and filters", () => {
    render(<Results outcome={outcome()} onRun={() => {}} />);
    expect(screen.getByText("2 of 4 goal results did not pass")).toBeTruthy();
    // Every cell names its goal, browser and verdict for screen readers.
    expect(screen.getByRole("button", { name: "Check out in WebKit: Blocked. Show steps" })).toBeTruthy();
    const findings = screen.getByRole("heading", { name: "Findings" }).closest("section")!;
    expect(within(findings).getByText("All browsers · goal 2, step 1")).toBeTruthy();
    fireEvent.click(within(findings).getByRole("button", { name: /Errors/ }));
    expect(within(findings).queryByText("Total ignores quantity")).toBeNull();
    expect(within(findings).getByText("TypeError: x is null")).toBeTruthy();
  });

  it("opens the steps of a result", () => {
    render(<Results outcome={outcome()} onRun={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "Check out in Chromium: Fail. Show steps" }));
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByText("Reported a high bug")).toBeTruthy();
    expect(within(dialog).getByText("Chromium · goal 2 · 1 step")).toBeTruthy();
  });
});

describe("toRequest", () => {
  const plan = { browsers: ["chromium", "firefox", "webkit"] } as unknown as Plan;
  it("only sends what differs from the plan", () => {
    const all = { browsers: plan.browsers, viewport: "plan" as const, headed: false, video: false, trace: false };
    expect(toRequest(plan, all)).toEqual({ headed: false, video: false, trace: false });
    expect(toRequest(plan, { ...all, browsers: ["webkit", "chromium"], viewport: "phone", video: true })).toEqual({
      headed: false,
      video: true,
      trace: false,
      browsers: ["chromium", "webkit"],
      viewport: "phone",
    });
  });
});
