// Test-Arena Playwright sidecar.
//
// Reads JSON-RPC 2.0 requests from stdin (one per line) and writes responses
// to stdout (one per line). Logs go to stderr so they never corrupt the protocol.
// See docs/ARCHITECTURE.md, "Driver protocol".

import { createInterface } from "node:readline";
import { chromium, firefox, webkit, type Browser, type BrowserType, type Page } from "playwright";

type Engine = "chromium" | "firefox" | "webkit";

interface Session {
  browser: Browser;
  page: Page;
  events: { kind: string; message: string }[];
}

type Action =
  | { type: "click"; element: string }
  | { type: "fill"; element: string; value: string }
  | { type: "press"; key: string }
  | { type: "navigate"; url: string }
  | { type: "scroll"; dy: number }
  | { type: "wait"; ms: number };

const engines: Record<Engine, BrowserType> = { chromium, firefox, webkit };
const sessions = new Map<string, Session>();
let nextSession = 1;

function session(id: unknown): Session {
  const s = sessions.get(String(id));
  if (!s) throw new Error(`unknown session ${String(id)}`);
  return s;
}

const methods: Record<string, (p: any) => Promise<unknown>> = {
  async "browser.launch"(p) {
    const engine = engines[p.engine as Engine];
    if (!engine) throw new Error(`unknown engine ${p.engine}`);
    const browser = await engine.launch({ headless: p.headless ?? true });
    const page = await browser.newPage({ viewport: p.viewport ?? { width: 1280, height: 800 } });
    const events: Session["events"] = [];
    page.on("console", (m) => {
      if (m.type() === "error") events.push({ kind: "console", message: m.text() });
    });
    page.on("pageerror", (e) => events.push({ kind: "pageerror", message: e.message }));
    page.on("requestfailed", (r) =>
      events.push({ kind: "requestfailed", message: `${r.method()} ${r.url()} ${r.failure()?.errorText ?? ""}` }),
    );
    const sessionId = `${p.engine}-${nextSession++}`;
    sessions.set(sessionId, { browser, page, events });
    return { sessionId };
  },

  async "page.goto"(p) {
    const { page } = session(p.sessionId);
    const response = await page.goto(p.url, { waitUntil: "load" });
    return { status: response?.status() ?? null, finalUrl: page.url() };
  },

  async "page.observe"(p) {
    const s = session(p.sessionId);
    const snapshot = await s.page.locator("body").ariaSnapshot();
    const events = s.events.splice(0, s.events.length);
    return { url: s.page.url(), title: await s.page.title(), snapshot, events, screenshot: null };
  },

  // Phase 0: `element` is a Playwright selector (e.g. `role=button[name="Sign up"]`).
  // Phase 1 switches to element refs taken from the latest observation.
  async "page.act"(p) {
    const { page } = session(p.sessionId);
    const a = p.action as Action;
    try {
      switch (a.type) {
        case "click":
          await page.locator(a.element).first().click({ timeout: 10_000 });
          break;
        case "fill":
          await page.locator(a.element).first().fill(a.value, { timeout: 10_000 });
          break;
        case "press":
          await page.keyboard.press(a.key);
          break;
        case "navigate":
          await page.goto(a.url);
          break;
        case "scroll":
          await page.mouse.wheel(0, a.dy);
          break;
        case "wait":
          await page.waitForTimeout(Math.min(a.ms, 10_000));
          break;
        default:
          throw new Error(`unsupported action ${JSON.stringify(a)}`);
      }
      return { ok: true, error: null };
    } catch (e) {
      return { ok: false, error: e instanceof Error ? e.message : String(e) };
    }
  },

  async "session.close"(p) {
    const s = session(p.sessionId);
    sessions.delete(String(p.sessionId));
    await s.browser.close();
    return {};
  },
};

function send(message: object) {
  process.stdout.write(JSON.stringify(message) + "\n");
}

const rl = createInterface({ input: process.stdin });
rl.on("line", async (line) => {
  let req: { id?: number; method?: string; params?: unknown };
  try {
    req = JSON.parse(line);
  } catch {
    send({ jsonrpc: "2.0", id: null, error: { code: -32700, message: "parse error" } });
    return;
  }
  const handler = req.method ? methods[req.method] : undefined;
  if (!handler) {
    send({ jsonrpc: "2.0", id: req.id ?? null, error: { code: -32601, message: `unknown method ${req.method}` } });
    return;
  }
  try {
    const result = await handler(req.params ?? {});
    send({ jsonrpc: "2.0", id: req.id, result });
  } catch (e) {
    send({ jsonrpc: "2.0", id: req.id, error: { code: -32000, message: e instanceof Error ? e.message : String(e) } });
  }
});

rl.on("close", async () => {
  for (const s of sessions.values()) await s.browser.close().catch(() => {});
  process.exit(0);
});
