// End-to-end test of the sidecar over JSON-RPC. Needs installed browsers;
// TEST_ENGINES picks them (default: chromium).
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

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
      assert.deepEqual(out, { ok: true, error: null });
      out = await call("page.act", { sessionId, action: { type: "click", element: `[ref=${greet}]` } });
      assert.deepEqual(out, { ok: true, error: null });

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
