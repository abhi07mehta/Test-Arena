// End-to-end test of the sidecar over JSON-RPC. Needs installed browsers;
// TEST_ENGINES picks them (default: chromium).
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { createServer } from "node:http";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const script = fileURLToPath(new URL("../dist/index.js", import.meta.url));
const engines = (process.env.TEST_ENGINES ?? "chromium").split(",").map((e) => e.trim()).filter(Boolean);

const PAGE = `<!doctype html><title>Shop</title><h1>Shop</h1><p id=msg>Welcome</p>
<label>Email <input id=email></label>
<button onclick="msg.textContent='Hello ' + email.value">Greet</button>`;

function startSidecar() {
  const child = spawn(process.execPath, [script], { stdio: ["pipe", "pipe", "inherit"] });
  const pending = new Map();
  createInterface({ input: child.stdout }).on("line", (line) => {
    const msg = JSON.parse(line);
    pending.get(msg.id)?.(msg);
    pending.delete(msg.id);
  });
  let nextId = 1;
  const call = (method, params) =>
    new Promise((resolve, reject) => {
      const id = nextId++;
      pending.set(id, (msg) => (msg.error ? reject(new Error(msg.error.message)) : resolve(msg.result)));
      child.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    });
  return { call, stop: () => child.stdin.end() };
}

function refOf(snapshot, pattern) {
  const line = snapshot.split("\n").find((l) => pattern.test(l));
  assert.ok(line, `no line matching ${pattern} in:\n${snapshot}`);
  return /\[ref=([^\]]+)\]/.exec(line)[1];
}

for (const engine of engines) {
  test(`${engine}: observe returns refs and act resolves them`, async () => {
    const { call, stop } = startSidecar();
    try {
      const { sessionId } = await call("browser.launch", { engine, headless: true });
      await call("page.goto", { sessionId, url: "data:text/html," + encodeURIComponent(PAGE) });

      let obs = await call("page.observe", { sessionId });
      assert.equal(obs.title, "Shop");
      const email = refOf(obs.snapshot, /textbox "Email"/);
      const greet = refOf(obs.snapshot, /button "Greet"/);

      let out = await call("page.act", { sessionId, action: { type: "fill", element: email, value: "Ada" } });
      assert.deepEqual(out, { ok: true, error: null, locator: "page.getByRole('textbox', { name: 'Email', exact: true })" });
      out = await call("page.act", { sessionId, action: { type: "click", element: `[ref=${greet}]` } });
      assert.deepEqual(out, { ok: true, error: null, locator: "page.getByRole('button', { name: 'Greet', exact: true })" });
      out = await call("page.act", { sessionId, action: { type: "press", key: "Tab" } });
      assert.deepEqual(out, { ok: true, error: null, locator: null });

      obs = await call("page.observe", { sessionId });
      assert.match(obs.snapshot, /Hello Ada/);

      out = await call("page.act", { sessionId, action: { type: "click", element: "e9999" } });
      assert.equal(out.ok, false);
      assert.ok(out.error);

      await call("session.close", { sessionId });
    } finally {
      stop();
    }
  });
}

function serve(html) {
  return new Promise((resolve) => {
    const server = createServer((req, res) => {
      if (req.url === "/missing") {
        res.writeHead(404).end();
        return;
      }
      res.writeHead(200, { "content-type": "text/html" });
      res.end(html);
    });
    server.listen(0, "127.0.0.1", () => resolve({ server, origin: `http://127.0.0.1:${server.address().port}` }));
  });
}

for (const engine of engines) {
  test(`${engine}: navigations outside the allowed origins are blocked`, async () => {
    const outside = await serve("<title>Outside</title><p>outside");
    const home = await serve(`<title>Home</title><a href="${outside.origin}/x">Leave</a><img src="${outside.origin}/pixel">`);
    const { call, stop } = startSidecar();
    try {
      const { sessionId } = await call("browser.launch", { engine, headless: true, allowedOrigins: [home.origin] });
      await call("page.goto", { sessionId, url: home.origin + "/" });
      let obs = await call("page.observe", { sessionId });
      const leave = refOf(obs.snapshot, /link "Leave"/);

      // Clicking works, but the navigation it starts is stopped and reported.
      const out = await call("page.act", { sessionId, action: { type: "click", element: leave } });
      assert.equal(out.ok, true);
      await new Promise((r) => setTimeout(r, 500));
      obs = await call("page.observe", { sessionId });
      assert.equal(obs.title, "Home");
      assert.ok(obs.url.startsWith(home.origin), obs.url);
      assert.deepEqual(
        obs.events.filter((e) => e.kind === "blocked").map((e) => e.message),
        [`${outside.origin}/x`],
      );

      // A direct navigation fails as an action.
      const nav = await call("page.act", { sessionId, action: { type: "navigate", url: outside.origin } });
      assert.equal(nav.ok, false);

      await call("session.close", { sessionId });
    } finally {
      stop();
      home.server.close();
      outside.server.close();
    }
  });
}

for (const engine of engines) {
  test(`${engine}: observe saves a screenshot and reports HTTP errors`, async () => {
    const site = await serve('<title>Evidence</title><p>hi</p><script>fetch("/missing")</script>');
    const dir = mkdtempSync(join(tmpdir(), "testarena-shot-"));
    const { call, stop } = startSidecar();
    try {
      const { sessionId } = await call("browser.launch", { engine, headless: true });
      await call("page.goto", { sessionId, url: site.origin + "/" });
      await new Promise((r) => setTimeout(r, 300));
      const path = join(dir, "step.png");
      const obs = await call("page.observe", { sessionId, screenshot: true, screenshotPath: path });
      assert.equal(obs.screenshot, path);
      const png = readFileSync(path);
      assert.deepEqual([...png.subarray(1, 4)], [0x50, 0x4e, 0x47]); // "PNG"
      assert.ok(
        obs.events.some((e) => e.kind === "http" && e.message === `404 GET ${site.origin}/missing`),
        JSON.stringify(obs.events),
      );
      const plain = await call("page.observe", { sessionId });
      assert.equal(plain.screenshot, null);
      await call("session.close", { sessionId });
    } finally {
      stop();
      site.server.close();
      rmSync(dir, { recursive: true, force: true });
    }
  });
}

for (const engine of engines) {
  test(`${engine}: a phone viewport is small and has touch`, async () => {
    const { call, stop } = startSidecar();
    try {
      const { sessionId } = await call("browser.launch", {
        engine,
        headless: true,
        viewport: { width: 390, height: 844, mobile: true },
      });
      const page = `<!doctype html><meta name=viewport content="width=device-width">
<script>document.title = innerWidth + " " + ("ontouchstart" in window)</script>`;
      await call("page.goto", { sessionId, url: "data:text/html," + encodeURIComponent(page) });
      const obs = await call("page.observe", { sessionId });
      assert.equal(obs.title, "390 true");
      await call("session.close", { sessionId });
    } finally {
      stop();
    }
  });
}

for (const engine of engines) {
  test(`${engine}: the axe audit finds an image without alt text`, async () => {
    const { call, stop } = startSidecar();
    try {
      const { sessionId } = await call("browser.launch", { engine, headless: true });
      // A strict CSP must not stop the audit.
      const page = `<!doctype html><html lang=en><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:"><title>A11y</title><main><h1>Hi</h1><img src="data:image/gif;base64,R0lGODlhAQABAAAAACw=">
<button></button></main>`;
      await call("page.goto", { sessionId, url: "data:text/html," + encodeURIComponent(page) });
      const { violations } = await call("page.evaluate", { sessionId, script: "axe" });
      const ids = violations.map((v) => v.id);
      assert.ok(ids.includes("image-alt"), ids.join(","));
      assert.ok(ids.includes("button-name"), ids.join(","));
      // A second run reuses the injected script.
      const again = await call("page.evaluate", { sessionId, script: "axe" });
      assert.equal(again.violations.length, violations.length);
      await assert.rejects(call("page.evaluate", { sessionId, script: "alert(1)" }), /not allowed/);
      await call("session.close", { sessionId });
    } finally {
      stop();
    }
  });
}

for (const engine of engines) {
  test(`${engine}: records a video and a trace when asked`, async () => {
    const dir = mkdtempSync(join(tmpdir(), "ta-video-"));
    const { call, stop } = startSidecar();
    try {
      const { sessionId } = await call("browser.launch", { engine, headless: true, recordVideo: dir, trace: true });
      await call("page.goto", { sessionId, url: "data:text/html," + encodeURIComponent(PAGE) });
      await call("page.observe", { sessionId });
      const out = await call("session.close", { sessionId, tracePath: join(dir, "trace.zip") });
      assert.equal(out.trace, join(dir, "trace.zip"));
      assert.equal(out.video, join(dir, "video.webm"));
      assert.ok(readFileSync(out.trace).length > 1000);
      assert.ok(readFileSync(out.video).length > 0);
    } finally {
      stop();
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test(`${engine}: closing without recording returns no paths`, async () => {
    const { call, stop } = startSidecar();
    try {
      const { sessionId } = await call("browser.launch", { engine, headless: true });
      assert.deepEqual(await call("session.close", { sessionId }), { trace: null, video: null });
    } finally {
      stop();
    }
  });
}
