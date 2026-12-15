// Test-Arena Playwright sidecar.
//
// Reads JSON-RPC 2.0 requests from stdin (one per line) and writes responses
// to stdout (one per line). Logs go to stderr so they never corrupt the protocol.
// See docs/ARCHITECTURE.md, "Driver protocol".

import { rename } from "node:fs/promises";
import { dirname, join } from "node:path";
import { createInterface } from "node:readline";
import { chromium, firefox, webkit, type Browser, type BrowserType, type Page } from "playwright";
import { MAX_SNAPSHOT_CHARS, parseRef, truncateSnapshot } from "./refs.js";
import { isAllowedNavigation } from "./scope.js";
import { pageOptions } from "./viewport.js";
import { audit } from "./audit.js";
import { roleLocatorCode, roleOf, selectorLocatorCode } from "./codegen.js";

type Engine = "chromium" | "firefox" | "webkit";

interface Session {
  browser: Browser;
  page: Page;
  events: { kind: string; message: string }[];
  /** Full snapshot from the latest observation, to name elements by role. */
  snapshot: string;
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

function locate(page: Page, element: string) {
  const ref = parseRef(element);
  return ref ? page.locator(`aria-ref=${ref}`) : page.locator(element).first();
}

/**
 * Code for a locator that finds the same element without snapshot refs, or
 * null. Role locators are checked to resolve to exactly the target element.
 */
async function stableLocator(page: Page, snapshot: string, element: string): Promise<string | null> {
  const ref = parseRef(element);
  if (!ref) return selectorLocatorCode(element);
  // Role locators search the main frame; an element in an iframe fails the
  // identity check below and gets no locator.
  const rn = roleOf(snapshot, ref);
  if (!rn) return null;
  try {
    const target = await page.locator(`aria-ref=${ref}`).elementHandle({ timeout: 2_000 });
    if (!target) return null;
    const candidates = page.getByRole(rn.role as any, rn.name !== null ? { name: rn.name, exact: true } : {});
    const matches = await candidates.evaluateAll((els, t) => els.map((e) => e === t), target);
    const nth = matches.indexOf(true);
    if (nth < 0 || matches.length > 20) return null;
    return roleLocatorCode(rn, nth, matches.length);
  } catch {
    return null;
  }
}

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
    const opts = pageOptions(p.engine as Engine, p.viewport);
    const page = await browser.newPage({
      ...opts,
      ...(typeof p.recordVideo === "string" ? { recordVideo: { dir: p.recordVideo, size: opts.viewport } } : {}),
    });
    if (p.trace === true) {
      await page.context().tracing.start({ screenshots: true, snapshots: true });
    }
    const events: Session["events"] = [];
    page.on("console", (m) => {
      if (m.type() === "error") events.push({ kind: "console", message: m.text() });
    });
    page.on("pageerror", (e) => events.push({ kind: "pageerror", message: e.message }));
    page.on("response", (r) => {
      if (r.status() >= 400) events.push({ kind: "http", message: `${r.status()} ${r.request().method()} ${r.url()}` });
    });
    page.on("requestfailed", (r) =>
      events.push({ kind: "requestfailed", message: `${r.method()} ${r.url()} ${r.failure()?.errorText ?? ""}` }),
    );
    // Scope guard: main-frame navigations outside the allowed origins are
    // dropped and reported. Requests for scripts, images, fonts etc. on other
    // origins still load.
    const allowedOrigins: string[] = Array.isArray(p.allowedOrigins) ? p.allowedOrigins : [];
    if (allowedOrigins.length > 0) {
      await page.route("**/*", (route, request) => {
        if (
          request.isNavigationRequest() &&
          request.frame() === page.mainFrame() &&
          !isAllowedNavigation(request.url(), allowedOrigins)
        ) {
          events.push({ kind: "blocked", message: request.url() });
          // A 204 response makes the browser drop the navigation and stay on
          // the current page; aborting would show an error page instead.
          return route.fulfill({ status: 204 });
        }
        return route.fallback();
      });
    }
    const sessionId = `${p.engine}-${nextSession++}`;
    sessions.set(sessionId, { browser, page, events, snapshot: "" });
    return { sessionId };
  },

  async "page.goto"(p) {
    const { page } = session(p.sessionId);
    const response = await page.goto(p.url, { waitUntil: "load" });
    return { status: response?.status() ?? null, finalUrl: page.url() };
  },

  // The snapshot tags elements with refs (`[ref=e5]`, `[ref=f1e2]` inside iframes).
  // Refs stay valid until the next observation.
  async "page.observe"(p) {
    const s = session(p.sessionId);
    s.snapshot = await s.page.ariaSnapshot({ mode: "ai" });
    const snapshot = truncateSnapshot(s.snapshot, p.maxChars ?? MAX_SNAPSHOT_CHARS);
    let screenshot: string | null = null;
    if (typeof p.screenshotPath === "string") {
      // Evidence is best effort: retry once (busy machines can be slow to
      // paint), and never fail the step over a screenshot.
      for (let attempt = 1; attempt <= 2 && screenshot === null; attempt++) {
        try {
          await s.page.screenshot({ path: p.screenshotPath, timeout: 10_000, animations: "disabled" });
          screenshot = p.screenshotPath;
        } catch (e) {
          console.error(`screenshot attempt ${attempt} failed: ${e instanceof Error ? e.message : String(e)}`);
        }
      }
    }
    const events = s.events.splice(0, s.events.length);
    return { url: s.page.url(), title: await s.page.title(), snapshot, events, screenshot };
  },

  // `element` is a ref from the latest observation (`e5`); anything else is
  // treated as a Playwright selector, which scripted plans and tests use.
  async "page.act"(p) {
    const s = session(p.sessionId);
    const { page } = s;
    const a = p.action as Action;
    // Name the element before acting: a click may leave the page.
    const locator = a.type === "click" || a.type === "fill" ? await stableLocator(page, s.snapshot, a.element) : null;
    try {
      switch (a.type) {
        case "click":
          await locate(page, a.element).click({ timeout: 10_000 });
          break;
        case "fill":
          await locate(page, a.element).fill(a.value, { timeout: 10_000 });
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
      return { ok: true, error: null, locator };
    } catch (e) {
      return { ok: false, error: e instanceof Error ? e.message : String(e), locator };
    }
  },

  async "page.evaluate"(p) {
    const { page } = session(p.sessionId);
    // Allow-listed, bundled scripts only.
    switch (p.script) {
      case "axe":
        return { violations: await audit(page) };
      default:
        throw new Error(`script ${String(p.script)} is not allowed`);
    }
  },
  // Saves the trace (when started and `tracePath` is given) and returns the
  // paths of the trace and the video, if any.
  async "session.close"(p) {
    const s = session(p.sessionId);
    sessions.delete(String(p.sessionId));
    let trace: string | null = null;
    let videoPath: string | null = null;
    // Evidence is best effort; the browser process is closed whatever fails.
    try {
      if (typeof p.tracePath === "string") {
        try {
          await s.page.context().tracing.stop({ path: p.tracePath });
          trace = p.tracePath;
        } catch (e) {
          console.error(`saving the trace failed: ${e instanceof Error ? e.message : String(e)}`);
        }
      }
      const video = s.page.video();
      await s.page.context().close(); // finishes the video file
      if (video) {
        try {
          const raw = await video.path();
          // Playwright names videos randomly; give it a stable name.
          videoPath = join(dirname(raw), "video.webm");
          await rename(raw, videoPath);
        } catch (e) {
          console.error(`saving the video failed: ${e instanceof Error ? e.message : String(e)}`);
          videoPath = null;
        }
      }
    } catch (e) {
      console.error(`closing the page failed: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      await s.browser.close().catch(() => {});
    }
    return { trace, video: videoPath };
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
