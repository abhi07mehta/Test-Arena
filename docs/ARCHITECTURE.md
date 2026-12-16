# Test-Arena architecture

Dec 15, 2026

> Living version: [Test-Arena architecture](https://claude.ai/artifact/MPCvZ7pBXRffDxFSSgkLtu). This file is a snapshot.

## Context and design principles

Test-Arena is a Rust core that orchestrates AI agents driving real browsers through a Playwright sidecar, wrapped in a Tauri desktop app and a CLI. Requirements come from the [Test-Arena product requirements](https://claude.ai/artifact/KpAU8AYEX6M5Y58B8MJV6D).

**Principles**

1. **Local-first.** Everything runs on the user's machine; the only outbound traffic is to the model provider the user chooses.
2. **Each part does what it is best at.** Rust for orchestration, concurrency, storage and the app; Playwright for browsers; the model for judgement.
3. **Swappable edges.** Model providers and browser drivers sit behind Rust traits, so Ollama can replace Claude and WebDriver BiDi can later replace Playwright.
4. **Evidence over opinion.** Every verdict links to screenshots, logs or DOM state captured at that step.
5. **One core, two front ends.** The desktop app and the CLI call the same `testarena-core` crate.
6. **Plain files.** Test plans are YAML in the user's repo; results are SQLite plus a folder of artifacts.

## System overview

```mermaid
flowchart TB
  subgraph machine["Your machine"]
    desktop["Desktop app<br/>Tauri 2 + React UI"] --> core
    cli["CLI<br/>test-arena run, for CI"] --> core
    core["testarena-core<br/>plans, scheduler, agent loop, checks,<br/>storage, reports, Playwright export"]
    core --> storage["Storage<br/>SQLite + artifacts"]
    core --> drv["testarena-driver<br/>JSON-RPC client"]
    core --> ai["testarena-ai<br/>ModelProvider trait"]
    drv -- "stdin / stdout" --> side["Sidecar<br/>Playwright on Node"]
    side --> chromium[Chromium]
    side --> firefox[Firefox]
    side --> webkit[WebKit]
  end
  ai -- HTTPS --> providers["Model providers<br/>Claude, OpenAI or local Ollama"]
```

Both front ends call one core; the core reaches browsers only through the driver bridge and the sidecar, and reaches models only through the AI layer.

## Components

The system is five parts: two front ends, one core, a browser driver and pluggable model providers.

| Component | Crate / package | Language | Responsibility |
| --- | --- | --- | --- |
| Desktop app | `apps/desktop` | Rust (Tauri 2) + TypeScript UI | Plan editor, run launcher, live view, reports, settings |
| CLI | `crates/testarena-cli` | Rust (`clap`) | `init`, `run`, `report`, `doctor`; exit code reflects verdicts for CI |
| Core | `crates/testarena-core` | Rust | Plan parsing, run scheduler, agent loop, checks, storage, export |
| AI layer | `crates/testarena-ai` | Rust | `ModelProvider` trait; Anthropic, OpenAI-compatible and Ollama clients; prompt building; token accounting |
| Driver bridge | `crates/testarena-driver` | Rust | `BrowserDriver` trait; spawns and talks to the sidecar over JSON-RPC |
| Playwright sidecar | `driver/` | TypeScript (Node) | Launches Chromium/Firefox/WebKit, executes actions, captures snapshots, logs, traces |

**Key traits**

```rust
#[async_trait]
pub trait ModelProvider: Send + Sync {
    async fn next_action(&self, ctx: &AgentContext) -> Result<AgentDecision>;
}

#[async_trait]
pub trait BrowserDriver: Send + Sync {
    async fn launch(&self, opts: LaunchOptions) -> Result<SessionId>;
    async fn observe(&self, s: SessionId) -> Result<Observation>;
    async fn act(&self, s: SessionId, a: Action) -> Result<ActionOutcome>;
    async fn close(&self, s: SessionId) -> Result<()>;
}
```

## Agent loop and run lifecycle

Each browser in a run gets its own agent loop on a `tokio` task, so Chromium and Firefox progress in parallel and are compared afterwards.

```mermaid
flowchart LR
  launch["Launch<br/>browser + base_url"] --> observe["Observe<br/>a11y tree + events"]
  observe --> decide["Decide<br/>model picks action"] --> act["Act<br/>driver performs it"] --> verify["Verify<br/>outcome + checks"]
  verify --> done{"Goal met or<br/>budget spent?"}
  done -- "no, next step" --> observe
  done -- yes --> verdict["Verdict<br/>report + evidence"]
```

1. **Launch.** The scheduler loads the plan, resolves secrets and starts one session per browser.
2. **Observe.** The driver returns a compact accessibility tree with element refs, plus console and network events since the last step.
3. **Decide.** The AI layer sends the goal, history and observation; the model returns one structured action (JSON) or `finish` with a verdict and reason.
4. **Act.** The driver performs the action with Playwright and reports success or the error.
5. **Verify.** The core records the step, captures a screenshot, runs checks (errors, failed requests, axe-core on new pages) and opens findings.
6. **Stop** when the model returns `finish`, the step or cost budget is spent, or the run is cancelled.
7. **Compare.** After all browsers finish, the core diffs verdicts and screenshots per goal and writes the report.

## Driver protocol

Rust and the Playwright sidecar talk JSON-RPC 2.0 over the sidecar's stdin/stdout, one JSON message per line; large binaries (screenshots, video, traces) are written to the run's artifact folder and passed by path.

| Method | Params | Result |
| --- | --- | --- |
| `browser.launch` | `engine` (chromium / firefox / webkit), `headless`, `viewport` (`{width, height, mobile}`; `mobile` adds touch and, except in Firefox, mobile meta-viewport handling), `allowedOrigins` (empty = unrestricted), optional `recordVideo` (folder) and `trace` (bool) | `sessionId` |
| `page.goto` | `sessionId`, `url` | `status`, `finalUrl` |
| `page.observe` | `sessionId`, `screenshot` (bool), `screenshotPath` (PNG to write), optional `maxChars` (default 30000) | `url`, `title`, `snapshot` (accessibility tree with element refs, truncated to `maxChars`), `events`, `screenshot` path or null |
| `page.act` | `sessionId`, `action`: `{type, ...}` with type click / fill (`element`, `value`) / press (`key`) / navigate (`url`) / scroll (`dy`) / wait (`ms`) | `ok`, `error`, `locator`: for click and fill, Playwright code that finds the same element without refs (a role locator checked to match exactly that element, or `page.locator(selector)` for selectors), else null |
| `page.evaluate` | `sessionId`, `script`: an allow-listed name, today only `axe` (axe-core WCAG 2.1 A/AA scan); anything else is refused | for `axe`: `violations`: `[{id, impact, help, helpUrl, nodes, targets}]` (`nodes` counts elements, `targets` lists up to 3 selectors) |
| `session.close` | `sessionId`, optional `tracePath` (where to save a trace started at launch) | `trace`, `video` (`<recordVideo>/video.webm`): paths or null |

Page events (`console` errors, `pageerror`, `requestfailed`, `http` for 4xx/5xx responses, `blocked`) are buffered by the sidecar and returned with the next `page.observe`; the core records them against that step.

```json
{"jsonrpc":"2.0","id":7,"method":"page.act","params":{"sessionId":"firefox-1","action":{"type":"click","element":"e42"}}}
{"jsonrpc":"2.0","id":7,"result":{"ok":true,"error":null}}
```

Element refs (`e42`, or `f1e3` inside an iframe) come from the latest `page.observe` (Playwright's `ariaSnapshot({ mode: "ai" })`) and are resolved with the `aria-ref=` locator. The sidecar also accepts `ref=e42` and `[ref=e42]`; any other `element` string is treated as a Playwright selector, for scripted plans and tests. The model only ever sees refs, so it never writes CSS selectors; this keeps actions robust and lets the export step translate refs into Playwright role-based locators.

## Data model and storage

Plans live as YAML in the user's project; run results live in a folder per run plus a SQLite history database, both under the project's runs folder (`test-arena-runs/` by default), so results stay with the project.

**Plan file (`tests/checkout.yaml`)**

```yaml
name: Checkout
base_url: http://localhost:3000
browsers: [chromium, firefox]
viewport: desktop
model: anthropic/claude-sonnet
budget: { max_steps: 40, max_cost_usd: 0.50 }
secrets: [TEST_USER_EMAIL, TEST_USER_PASSWORD]
goals:
  - Log in with the test account
  - Add any item to the cart and complete checkout
  - Confirm an order number is shown
```

**SQLite history (`test-arena-runs/history.db`)**

One table, `runs` (`id`, `plan`, `base_url`, `started_at`, `passed`, `model`, `cost_usd`, `run_dir`, `report_json`), with the schema version in `PRAGMA user_version`. Each finished run stores its whole `RunReport` as JSON, so queries stay simple and reports from older versions still load. Before a run's report is written it is compared with the latest run of the same plan and site: goal verdicts that changed (matched by goal text), new findings and findings that went away are stored as `changes` in the report and shown at the top of `report.html` and in the CLI output. Splitting results into per-step tables can wait until a query needs it.

Artifacts: each run folder (`test-arena-runs/<UTC timestamp>/` from the CLI) holds `report.json` (versioned `RunReport`), a self-contained `report.html` (no scripts, CSP `default-src 'none'`, all page and model text escaped, screenshots embedded as data URIs) and one `<engine>/` folder per browser with step screenshots (`gNN-sNN.png`), later also `video.webm` and `trace.zip`.

## Security and privacy

The model never sees secret values, and nothing leaves the machine except calls to the user's chosen model provider.

- **Secrets.** Stored in the OS keychain via the `keyring` crate. Plans reference them by name (`{{TEST_USER_PASSWORD}}`); the agent emits the placeholder and the driver substitutes the value at `page.act` time. Values are masked back to their placeholders in page snapshots, errors, logs, reports and prompts (values shorter than 4 characters are not masked). Videos and traces are the exception: they record the page as it was, typed values included, so they are off unless asked for and the CLI warns when a plan with secrets records a trace. `TESTARENA_SECRET_<NAME>` environment variables override the keychain for CI.
- **API keys.** Model provider keys can also live in the keychain (`test-arena secret set ANTHROPIC_API_KEY`); environment variables win. They never go in plan files or the run history.
- **Scope guard.** Each plan has an allow-list of origins: the `base_url` origin plus `allowed_origins`. The core refuses `navigate` actions outside it, and the sidecar (given `allowedOrigins` at launch) answers any other main-frame navigation outside it with HTTP 204 so the browser stays put; both are recorded as `blocked_navigation` findings. Subresources from other origins still load.
- **Prompt injection.** Page text is passed to the model as untrusted data in a delimited block (goals and personas come from the plan and sit outside it); the action set is fixed (click, fill, press, select, scroll, wait, navigate within scope, finish), so page content cannot make the agent run code or reach the file system.
- **Sidecar sandbox.** `page.evaluate` only runs bundled, allow-listed scripts (axe-core, web-vitals); the model cannot send arbitrary JavaScript.
- **No telemetry** by default; an opt-in, anonymous crash report can be added later and documented.
- **Supply chain.** `cargo deny` and `npm audit` in CI; pinned Playwright and browser versions; signed release builds from Phase 3.

## Tech stack

Rust carries the app and the engine; TypeScript is limited to the UI and the thin Playwright sidecar.

| Layer | Choice | Why |
| --- | --- | --- |
| Desktop shell | Tauri 2 | Small installers, Rust backend, web UI for rich reports |
| UI | TypeScript, React, Vite, Tailwind | Fast to build tables, timelines and screenshot comparisons |
| Async runtime | `tokio` | Parallel browser sessions and model calls |
| CLI | `clap` | Standard Rust CLI parsing |
| Serialization | `serde`, `serde_json`, `serde_yaml` | Plans, RPC messages, reports |
| HTTP to models | `reqwest` | Anthropic, OpenAI-compatible and Ollama APIs |
| Storage | SQLite via `rusqlite` (bundled) | Local, zero-setup run history; no system library or async driver needed |
| Secrets | `keyring` | OS keychain on Windows, macOS, Linux |
| Logging | `tracing` | Structured logs per run and step |
| Errors | `thiserror` (libs), `anyhow` (bins) | Typed errors in the core, simple ones at the edges |
| Browser automation | Playwright on Node 20+ | Chromium, Firefox and WebKit from one API, traces and video |
| Accessibility | axe-core | Industry-standard rule set |
| Visual diff | `image` crate + perceptual diff | Cross-browser screenshot comparison |
| Test export | Playwright Test (TypeScript) | Teams keep and run tests without Test-Arena |

## Repository layout

One Cargo workspace holds every Rust crate; the UI and the sidecar are separate Node packages inside the same repo ([github.com/abhi07mehta/Test-Arena](https://github.com/abhi07mehta/Test-Arena)).

```text
test-arena/
├── Cargo.toml              # workspace root
├── crates/
│   ├── testarena-core/     # plans, scheduler, agent loop, checks, storage
│   ├── testarena-ai/       # ModelProvider trait + Anthropic, OpenAI, Ollama
│   ├── testarena-driver/   # BrowserDriver trait + sidecar JSON-RPC client
│   └── testarena-cli/      # `test-arena` binary
├── apps/
│   └── desktop/            # Tauri 2 app (src-tauri/ + ui/)
├── driver/                 # Playwright sidecar (TypeScript)
├── examples/plans/         # sample YAML test plans
├── demo-app/               # web app with planted bugs, for benchmarking
├── docs/                   # PRD.md, ARCHITECTURE.md, adr/
└── .github/workflows/      # CI and release
```

## Build, CI and release

Pull requests are gated locally with `scripts/ci-local.sh --report` (the same checks as Linux CI, from a clean
checkout, plus `cargo deny` and a packaging test), which records the result on the PR. GitHub Actions runs Linux
after every merge to `main`, the full Linux/macOS/Windows matrix nightly, and on PRs labelled `full-ci`.

| Workflow | Trigger | Steps |
| --- | --- | --- |
| `ci.yml` | Push to main, nightly, `full-ci` label, manual | `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test` (Linux; macOS and Windows nightly); `cargo deny`; sidecar build and tests in Chromium, Firefox and WebKit; desktop UI build and Vitest tests plus `fmt`/`clippy`/`test` of `apps/desktop/src-tauri` (its own Cargo workspace) on Linux |
| `e2e.yml` | Push to main, nightly, manual | Start the demo shop, run `demo-app/plans/e2e.yaml` in Chromium, Firefox and WebKit with a scripted model (`scripted/<file>`, no API key), check `report.json` against the expected verdicts and findings, upload the run folder |
| `release.yml` | Tag `v*`, manual (dry run) | Version check, CLI archives for 5 targets, Tauri installers with the sidecar bundled, optional signing and notarization, SBOM, `SHA256SUMS`, provenance attestation, GitHub release; optional npm and Homebrew publishing (see `docs/RELEASING.md`) |

**Live progress.** `RunOptions.progress` takes a `ProgressSink` that receives `browser_started`, `goal_started`,
`step`, `goal_finished` and `browser_finished` events (serde-tagged with `type`). The desktop app forwards them to
the UI as `run-progress` Tauri events; the CLI prints one line per finished goal to stderr.

**Personas.** A plan's `personas` (built-in ids or custom `{name, description}`, see `crates/testarena-core/src/persona.rs`)
turn each browser into one *lane* per persona. `run_plan` still spawns one task per browser; each task runs its lanes
one after another, each with a fresh browser session, its own step budget and its own evidence folder
(`<engine>-<persona id>`). A lane's `BrowserResult` carries its `persona`; progress events carry the persona id; run
history matches lanes by browser and persona. The persona reaches the model as a `PERSONA:` line before the goal, outside
the untrusted `<page>` block, because it comes from the plan. The driver protocol is unchanged.

**Architecture decisions**

| # | Decision | Alternative considered | Reason |
| --- | --- | --- | --- |
| ADR-1 | Playwright sidecar for browsers | Native Rust WebDriver BiDi / CDP | Only Playwright covers WebKit and gives traces now; revisit for v2 |
| ADR-2 | Tauri 2 for the desktop app | egui, Iced, Electron | Rich web UI with a small Rust-native binary |
| ADR-3 | Accessibility tree as the primary observation | Screenshot-only vision | Fewer tokens, stable element refs, better reliability |
| ADR-4 | YAML plans in the user's repo | Plans only in the app database | Reviewable and versioned in git |
| ADR-5 | SQLite for run history | Postgres, plain JSON files | Zero setup, queryable, single file |
| ADR-6 | MIT OR Apache-2.0 | GPL-3.0 | Rust ecosystem norm; easiest adoption |
