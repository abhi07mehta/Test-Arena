import { describe as group, expect, it } from "vitest";
import { ago, basename, describe, duration, money, planCost, plural } from "./format";
import type { Plan } from "../types";

group("money", () => {
  it("shows unknown, free, tiny and normal amounts", () => {
    expect(money(null)).toBe("—");
    expect(money(0)).toBe("free");
    expect(money(0.004)).toBe("< $0.01");
    expect(money(0.826)).toBe("≈ $0.83");
  });
});

group("duration", () => {
  it("formats seconds, minutes and hours", () => {
    expect(duration(41.6)).toBe("42 s");
    expect(duration(185)).toBe("3 min 05 s");
    expect(duration(3720)).toBe("1 h 02 min");
  });
});

group("ago", () => {
  const now = new Date("2026-12-15T12:00:00Z");
  it("is relative for recent times and a date after a week", () => {
    expect(ago("2026-12-15T11:59:50Z", now)).toBe("just now");
    expect(ago("2026-12-15T11:55:00Z", now)).toBe("5 min ago");
    expect(ago("2026-12-15T09:00:00Z", now)).toBe("3 h ago");
    expect(ago("2026-12-14T11:00:00Z", now)).toBe("yesterday");
    expect(ago("2026-12-01T12:00:00Z", now)).toBe("2026-12-01");
    expect(ago("not a date", now)).toBe("not a date");
  });
});

group("describe", () => {
  it("titles each kind of decision", () => {
    expect(describe({ decision: "act", action: { type: "click", element: "e5" }, reason: "open menu" })).toEqual({
      title: "Click e5",
      detail: "open menu",
    });
    expect(describe({ decision: "report", bug: "total wrong", severity: "high" }).title).toBe("Reported a high bug");
    expect(describe({ decision: "finish", verdict: "blocked", reason: "x" }).title).toBe("Finished: Blocked");
  });
});

group("planCost", () => {
  const base = { budget: { max_steps: 10, max_cost_usd: null }, estimated_max_cost_usd: 0.8 } as unknown as Plan;
  it("mentions the estimate and the cap", () => {
    expect(planCost(base)).toBe("about $0.80 if every step is used");
    expect(planCost({ ...base, budget: { max_steps: 10, max_cost_usd: 0.5 } })).toBe(
      "about $0.80 if every step is used · stops at $0.50",
    );
    expect(planCost({ ...base, estimated_max_cost_usd: 0 })).toBe("free (local or scripted model)");
    expect(planCost({ ...base, estimated_max_cost_usd: null })).toBe("unknown");
  });
});

group("small helpers", () => {
  it("basename and plural", () => {
    expect(basename("/a/b/plan.yaml")).toBe("plan.yaml");
    expect(basename("C:\\x\\y.yml")).toBe("y.yml");
    expect(plural(1, "goal")).toBe("1 goal");
    expect(plural(3, "goal")).toBe("3 goals");
  });
});
