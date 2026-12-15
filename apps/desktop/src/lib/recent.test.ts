import { describe, expect, it } from "vitest";
import { loadRecent, MAX_RECENT, recordResult, removeRecent, saveRecent, touchRecent } from "./recent";

function memory(): Storage {
  const m = new Map<string, string>();
  return {
    getItem: (k) => m.get(k) ?? null,
    setItem: (k, v) => void m.set(k, v),
    removeItem: (k) => void m.delete(k),
    clear: () => m.clear(),
    key: () => null,
    get length() {
      return m.size;
    },
  };
}

describe("recent plans", () => {
  it("moves a reopened plan to the top and keeps its last result", () => {
    let list = touchRecent([], "/a.yaml", "A");
    list = recordResult(list, "/a.yaml", false, "2026-12-15T10:00:00Z");
    list = touchRecent(list, "/b.yaml", "B");
    list = touchRecent(list, "/a.yaml", "A renamed");
    expect(list.map((p) => p.name)).toEqual(["A renamed", "B"]);
    expect(list[0].last).toEqual({ passed: false, at: "2026-12-15T10:00:00Z" });
    expect(removeRecent(list, "/a.yaml").map((p) => p.path)).toEqual(["/b.yaml"]);
  });

  it("keeps at most MAX_RECENT and survives bad storage", () => {
    const s = memory();
    let list = touchRecent([], "/0", "0");
    for (let i = 1; i < 20; i++) list = touchRecent(list, `/${i}`, `${i}`);
    saveRecent(list, s);
    expect(loadRecent(s)).toHaveLength(MAX_RECENT);
    s.setItem("test-arena.recent-plans", "{not json");
    expect(loadRecent(s)).toEqual([]);
    s.setItem("test-arena.recent-plans", JSON.stringify([{ path: 1 }, { path: "/x", name: "X" }]));
    expect(loadRecent(s)).toEqual([{ path: "/x", name: "X" }]);
  });
});
