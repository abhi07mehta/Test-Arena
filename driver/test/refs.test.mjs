import { test } from "node:test";
import assert from "node:assert/strict";
import { parseRef, truncateSnapshot } from "../dist/refs.js";

test("parseRef accepts the forms a model may write", () => {
  assert.equal(parseRef("e5"), "e5");
  assert.equal(parseRef(" ref=e12 "), "e12");
  assert.equal(parseRef("[ref=e3]"), "e3");
  assert.equal(parseRef("f1e2"), "f1e2");
});

test("parseRef leaves selectors alone", () => {
  assert.equal(parseRef('role=button[name="Go"]'), null);
  assert.equal(parseRef("#email"), null);
  assert.equal(parseRef("e5 button"), null);
});

test("truncateSnapshot keeps short snapshots and cuts long ones on a line", () => {
  assert.equal(truncateSnapshot("- a\n- b", 100), "- a\n- b");
  const long = Array.from({ length: 10 }, (_, i) => `- line ${i}`).join("\n");
  const cut = truncateSnapshot(long, 25);
  assert.ok(cut.startsWith("- line 0\n- line 1\n"));
  assert.match(cut, /snapshot truncated, 8 more line\(s\)/);
});
