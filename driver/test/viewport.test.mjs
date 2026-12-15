import { test } from "node:test";
import assert from "node:assert/strict";
import { DEFAULT_VIEWPORT, pageOptions } from "../dist/viewport.js";

test("no viewport means the desktop default", () => {
  assert.deepEqual(pageOptions("chromium", undefined), { viewport: DEFAULT_VIEWPORT });
});

test("desktop sizes add no touch", () => {
  assert.deepEqual(pageOptions("webkit", { width: 1440, height: 900, mobile: false }), {
    viewport: { width: 1440, height: 900 },
  });
});

test("mobile turns on touch, and isMobile except in Firefox", () => {
  const v = { width: 390, height: 844, mobile: true };
  assert.deepEqual(pageOptions("chromium", v), { viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  assert.deepEqual(pageOptions("firefox", v), { viewport: { width: 390, height: 844 }, hasTouch: true });
});
