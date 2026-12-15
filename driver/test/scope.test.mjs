import { test } from "node:test";
import assert from "node:assert/strict";
import { isAllowedNavigation } from "../dist/scope.js";

const allowed = ["http://localhost:3000", "https://auth.example.com/"];

test("no allow-list means no restriction", () => {
  assert.ok(isAllowedNavigation("https://anything.example/", []));
});

test("allows listed origins, any path", () => {
  assert.ok(isAllowedNavigation("http://localhost:3000/cart?x=1", allowed));
  assert.ok(isAllowedNavigation("https://auth.example.com/login", allowed));
  assert.ok(isAllowedNavigation("https://AUTH.example.com:443/", allowed));
  assert.ok(isAllowedNavigation("about:blank", allowed));
});

test("blocks other origins, ports, schemes and lookalikes", () => {
  assert.ok(!isAllowedNavigation("http://localhost:3001/", allowed));
  assert.ok(!isAllowedNavigation("https://localhost:3000/", allowed));
  assert.ok(!isAllowedNavigation("https://evil.example/", allowed));
  assert.ok(!isAllowedNavigation("https://auth.example.com.evil.io/", allowed));
  assert.ok(!isAllowedNavigation("file:///etc/passwd", allowed));
  assert.ok(!isAllowedNavigation("data:text/html,hi", allowed));
  assert.ok(!isAllowedNavigation("not a url", allowed));
});
