import { describe, expect, it } from "vitest";
import { applyProgress, applyStarted, completion, KEEP_STEPS, startLive } from "./live";

describe("live run", () => {
  it("follows each browser through goals and steps", () => {
    let live = startLive(["chromium", "firefox"], ["a", "b"], 0);
    live = applyStarted(live, { run_dir: "/runs/1", browsers: ["firefox"], goals: ["a", "b"] });
    expect(live.lanes.map((l) => l.engine)).toEqual(["firefox"]);
    expect(live.runDir).toBe("/runs/1");

    live = applyProgress(live, { type: "browser_started", engine: "firefox" });
    live = applyProgress(live, { type: "goal_started", engine: "firefox", goal_index: 0, goal: "a" });
    live = applyProgress(live, {
      type: "step",
      engine: "firefox",
      goal_index: 0,
      step: 0,
      url: "http://x/",
      title: "X",
      screenshot: "firefox/g01-s01.png",
      summary: "Click e1 — r",
      ok: true,
    });
    live = applyProgress(live, { type: "goal_finished", engine: "firefox", goal_index: 0, verdict: "fail", reason: "no" });
    expect(live.lanes[0]).toMatchObject({ status: "running", goalIndex: null, verdicts: ["fail", null] });
    expect(completion(live)).toEqual({ done: 1, total: 2 });

    live = applyProgress(live, { type: "goal_finished", engine: "firefox", goal_index: 1, verdict: "pass", reason: "ok" });
    live = applyProgress(live, { type: "browser_finished", engine: "firefox", error: null });
    expect(live.lanes[0].status).toBe("done");
    expect(completion(live)).toEqual({ done: 2, total: 2 });
  });

  it("marks crashed browsers and ignores events for other browsers", () => {
    let live = startLive(["webkit"], ["a"], 0);
    live = applyProgress(live, { type: "browser_started", engine: "chromium" });
    expect(live.lanes[0].status).toBe("waiting");
    live = applyProgress(live, { type: "browser_finished", engine: "webkit", error: "could not launch" });
    expect(live.lanes[0]).toMatchObject({ status: "error", error: "could not launch" });
  });

  it("keeps only the latest steps", () => {
    let live = startLive(["chromium"], ["a"], 0);
    for (let i = 0; i < KEEP_STEPS + 5; i++) {
      live = applyProgress(live, {
        type: "step",
        engine: "chromium",
        goal_index: 0,
        step: i,
        url: "",
        title: "",
        screenshot: null,
        summary: "",
        ok: true,
      });
    }
    expect(live.lanes[0].steps).toHaveLength(KEEP_STEPS);
    expect(live.lanes[0].steps[0].step).toBe(5);
  });
  it("clears the current goal when it finishes and ignores unknown goals", () => {
    let live = startLive(["chromium"], ["a", "b"], 0);
    live = applyProgress(live, { type: "goal_started", engine: "chromium", goal_index: 0, goal: "a" });
    expect(live.lanes[0].goalIndex).toBe(0);
    live = applyProgress(live, { type: "goal_finished", engine: "chromium", goal_index: 0, verdict: "pass", reason: "ok" });
    expect(live.lanes[0].goalIndex).toBeNull();
    live = applyProgress(live, { type: "goal_finished", engine: "chromium", goal_index: 7, verdict: "fail", reason: "?" });
    expect(live.lanes[0].verdicts).toHaveLength(2);
    expect(completion(live)).toEqual({ done: 1, total: 2 });
  });
});
