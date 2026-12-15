import { test } from "node:test";
import assert from "node:assert/strict";
import { MAX_TARGETS, summarize } from "../dist/audit.js";

test("summarize keeps the rule, impact, count and a few targets", () => {
  const nodes = Array.from({ length: 5 }, (_, i) => ({ target: [`#n${i}`] }));
  const [v] = summarize([{ id: "image-alt", impact: "critical", help: "Images need alt text", helpUrl: "https://x/", nodes }]);
  assert.equal(v.id, "image-alt");
  assert.equal(v.impact, "critical");
  assert.equal(v.nodes, 5);
  assert.equal(v.targets.length, MAX_TARGETS);
  assert.equal(v.targets[0], "#n0");
});

test("summarize tolerates missing fields and nested iframe targets", () => {
  const [v] = summarize([{ id: "x", nodes: [{ target: [["iframe", "#a"]] }] }]);
  assert.deepEqual(v, { id: "x", impact: null, help: "x", helpUrl: "", nodes: 1, targets: ["iframe #a"] });
});
