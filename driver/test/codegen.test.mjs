import { test } from "node:test";
import assert from "node:assert/strict";
import { roleLocatorCode, roleOf, selectorLocatorCode, tsString } from "../dist/codegen.js";

const SNAP = `- generic [ref=e1]:
  - textbox "Email" [ref=e4]
  - button "Sign \\"in\\"" [ref=e5]
  - link "Read more" [ref=e6] [cursor=pointer]:
  - checkbox [ref=e7]
  - button "Go" [ref=e8]
  - button "Go" [ref=e18]`;

test("roleOf reads role and JSON-quoted name", () => {
  assert.deepEqual(roleOf(SNAP, "e4"), { role: "textbox", name: "Email" });
  assert.deepEqual(roleOf(SNAP, "e5"), { role: "button", name: 'Sign "in"' });
  assert.deepEqual(roleOf(SNAP, "e7"), { role: "checkbox", name: null });
  // e1 must not match e18's line, nor e8 match e18
  assert.deepEqual(roleOf(SNAP, "e18"), { role: "button", name: "Go" });
  assert.deepEqual(roleOf(SNAP, "e1"), { role: "generic", name: null });
  assert.equal(roleOf(SNAP, "e99"), null);
});

test("generated code quotes safely", () => {
  assert.equal(tsString("it's \\ ok\n"), "'it\\'s \\\\ ok\\n'");
  assert.equal(
    roleLocatorCode({ role: "button", name: "Go" }, 1, 2),
    "page.getByRole('button', { name: 'Go', exact: true }).nth(1)",
  );
  assert.equal(roleLocatorCode({ role: "checkbox", name: null }, 0, 1), "page.getByRole('checkbox')");
  assert.equal(selectorLocatorCode("input[name='q']"), "page.locator('input[name=\\'q\\']').first()");
});
