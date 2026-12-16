# Test-Arena

**AI-driven, cross-browser testing that runs on your machine.**

Give Test-Arena a URL and a goal in plain English. An AI agent tests your web app the way a human tester would — in Chromium, Firefox and WebKit at the same time — and hands back a bug report with evidence and a reusable Playwright test.

> **Status: Phase 0 (foundation).** The workspace, plan format, agent loop and Playwright sidecar are in place. The AI providers and desktop app land in Phase 1. See the [roadmap](docs/PRD.md#roadmap).

## Why Test-Arena

- **Local-first.** Tests `localhost` and private staging apps. Nothing leaves your machine except calls to the model provider you choose.
- **Bring your own model.** Claude, OpenAI-compatible APIs, or a fully local model through Ollama.
- **Real multi-engine testing.** The same flow in Chromium, Firefox and WebKit, with the differences reported.
- **Evidence, not opinions.** Every finding comes with steps, screenshots and console/network logs.
- **No lock-in.** Plans are YAML in your repo; passing runs export as standard Playwright tests.
- **Open source.** MIT OR Apache-2.0.

![The Test-Arena desktop app showing results for three browsers](docs/images/app-results.png)

## How it works

```mermaid
flowchart LR
  you["Plan: URL + goals"] --> core["Rust core<br/>agent loop"]
  core <--> ai["Model<br/>Claude / OpenAI / Ollama"]
  core <--> side["Playwright sidecar"]
  side --> b1[Chromium] & b2[Firefox] & b3[WebKit]
  core --> report["Report + Playwright test"]
```

The agent repeats **observe → decide → act → verify** until the goal is met or its budget runs out. Read the full [architecture](docs/ARCHITECTURE.md).

## Install

Test-Arena needs [Node.js](https://nodejs.org) 20+ for its browser driver. These channels go live with the first
release (see [docs/RELEASING.md](docs/RELEASING.md)); until then, build from source.

```bash
# macOS and Linux: verifies the checksum, installs browsers, links ~/.local/bin/test-arena
curl -fsSL https://raw.githubusercontent.com/abhi07mehta/Test-Arena/main/scripts/install.sh | sh

# Windows (PowerShell)
irm https://raw.githubusercontent.com/abhi07mehta/Test-Arena/main/scripts/install.ps1 | iex

# Homebrew (macOS, Linux)
brew install abhi07mehta/test-arena/test-arena

# npm (downloads and verifies the native release on first run)
npx test-arena doctor
```

The **desktop app** installers (`.dmg`, `.msi`, `.AppImage`, `.deb`) and plain archives are on
[Releases](https://github.com/abhi07mehta/Test-Arena/releases), with `SHA256SUMS`, an SPDX SBOM and build
provenance (`gh attestation verify <file> --repo abhi07mehta/Test-Arena`).

## Build from source

Requires [Rust](https://rustup.rs) 1.89+ and [Node.js](https://nodejs.org) 20+.

```bash
git clone https://github.com/abhi07mehta/Test-Arena.git
cd Test-Arena

# Build the Playwright sidecar and download browsers
cd driver && npm install && npm run build && npm run browsers && cd ..

# On Linux, also install the system libraries the browsers need (WebKit needs the most)
# cd driver && sudo npx playwright install-deps && cd ..

# Check your setup
cargo run -p testarena-cli -- doctor

# Let the agent test a page in Chromium and Firefox
export ANTHROPIC_API_KEY=...   # or pass --model ollama/qwen3:8b
cargo run -p testarena-cli -- run examples/plans/smoke.yaml
```

## Test plans

```yaml
name: Checkout
base_url: http://localhost:3000
browsers: [chromium, firefox, webkit]
viewport: desktop          # or tablet, phone, 1440x900
model: anthropic/claude-sonnet-5-5
budget: { max_steps: 40, max_cost_usd: 0.50 }
secrets: [TEST_USER_EMAIL, TEST_USER_PASSWORD]   # names only; values live in your OS keychain
goals:
  - Log in with the test account
  - Add any item to the cart and complete checkout
  - Confirm an order number is shown
```

### Exploration mode

Set `mode: explore` and the agent roams the site like a curious tester instead of following goals, trying pages, controls and forms and reporting every bug it finds ([example](examples/plans/explore.yaml)). Goals become optional focus areas that share the step budget. Uncaught page errors and HTTP 5xx responses are recorded as findings automatically. A browser passes only if nothing broken was found.

### Models

`model` is `provider/model-name`. API keys come from environment variables, never from the plan.

| Provider | Example | Environment |
| --- | --- | --- |
| Anthropic | `anthropic/claude-sonnet-5-5` | `ANTHROPIC_API_KEY`, optional `ANTHROPIC_BASE_URL` |
| OpenAI and OpenAI-compatible servers | `openai/gpt-5`, `openai/meta-llama/llama-4` | `OPENAI_API_KEY`; set `OPENAI_BASE_URL` (e.g. `http://localhost:1234/v1`) for OpenRouter, Groq, vLLM, LM Studio and others. A key is optional when a base URL is set. |
| Ollama (local) | `ollama/qwen3:8b` | Optional `OLLAMA_HOST` (default `http://localhost:11434`). No key; page content never leaves your machine. Run `ollama pull <model>` first. |

### Video and traces

Add `evidence: { video: true, trace: true }` to a plan, or pass `--video` / `--trace` to `test-arena run`, to keep a `video.webm` and a Playwright `trace.zip` per browser in the run folder. The report links to both; open a trace with `npx playwright show-trace <run>/<engine>/trace.zip`. They are off by default because they are large and record pages as they were, including anything typed, secrets too.

### History

Every run is recorded in `test-arena-runs/history.db` (SQLite, next to the run folders). After each run the CLI and the report say what changed since the previous run of the same plan: goals that regressed or got fixed, new findings and findings that went away. `test-arena history` lists past runs with links to their reports.

### Export a Playwright test

A passing run can become a regular [Playwright Test](https://playwright.dev/docs/intro) file that replays it without the AI:

```bash
test-arena export test-arena-runs/20261215-150506            # writes <run>/chromium.spec.ts
test-arena export test-arena-runs/20261215-150506 --browser webkit -o tests/checkout.spec.ts
```

Each click and fill uses a locator by role and accessible name (`page.getByRole('button', { name: 'Sign in', exact: true })`) that was checked during the run to match exactly the element the agent used. Secrets become `process.env.NAME` reads, and each goal ends with an assertion on the final address. Steps without a reliable locator are marked `TODO` for you to fill in.

### Accessibility

Every new page the agent visits (up to 50 per browser) is scanned with [axe-core](https://github.com/dequelabs/axe-core) against WCAG 2.1 A and AA. Problems appear in their own section of the report, most severe first, with the browsers that saw them. They do not change verdicts, and automated checks find only part of what a manual audit would. Turn the scan off with `checks: { accessibility: false }`.

### Browsers

`browsers` takes any of `chromium`, `firefox` and `webkit`, all run at the same time. WebKit is Playwright's build of Safari's engine, so it catches most Safari-only problems on every platform. Each browser's results, screenshots and findings are kept apart in the report. CI runs every change in all three.

### Personas

`personas` runs the same goals as different kinds of user. Every goal then runs once per browser and persona, each
in a fresh browser session; browsers still run at the same time, and each browser plays its personas one after
another. The report gets a column per browser and persona, a Personas section, and its own evidence folder per
lane (`chromium-impatient/g01-s03.png`).

```yaml
personas:
  - first-time-visitor   # finds everything through the page itself, never types URLs
  - impatient            # acts before pages settle, double-clicks submit, retries with back links
  - error-prone          # empty fields, typos, wrong formats, very long input, then the right values
  - power-user           # search, direct links and keyboard keys over long click paths
  - name: Screen-magnifier user
    description: Zooms in, reads slowly and scrolls a lot before acting.
```

A custom persona is a `name` and a plain-English `description` (an optional `id` names its folder; by default it
is made from the name). The persona only changes how the agent behaves: actions, scope, secrets and budgets are the
same. Each lane gets the full `budget.max_steps`, so the worst-case cost grows with the number of personas; the
estimate printed before a run includes them. `test-arena run --personas impatient,error-prone` tries built-in
personas without editing the plan, and `test-arena export --persona impatient` exports a persona's steps.

### Viewports

`viewport` sets the page size for every browser in the run: `desktop` (1280×800, the default), `tablet` (820×1180) or `phone` (390×844), or `WIDTHxHEIGHT` for a desktop window of any size. Tablet and phone also turn on touch events and mobile viewport handling (Firefox gets the size and touch only, as Playwright does not emulate mobile there). For a custom mobile size write `viewport: { width: 360, height: 740, mobile: true }`. `test-arena run --viewport phone` overrides the plan, so one plan can be checked at several sizes.

### Budget

`budget.max_steps` caps the browser actions per browser (per browser and persona with `personas`), shared by the plan's goals. `budget.max_cost_usd` caps the estimated model spend for the whole run, across all browsers: before every model call the run checks whether one more call per browser, at the average cost so far, would reach the cap, and if so the remaining goals stop as blocked. A run can still go slightly over when a single call costs far more than the average. The run summary and report show model calls, tokens and the estimated cost.

Costs are estimated from list prices built in for Anthropic models (Ollama and scripted runs cost nothing). For other models, or when prices change, give the price in US dollars per million tokens:

```yaml
budget:
  max_cost_usd: 1.00
  price: { input_per_mtok: 2.50, output_per_mtok: 10.00 }
```

A plan with `max_cost_usd` and no known price is refused before any browser starts. Estimates ignore prompt-cache discounts, so they err high.

### Scope

The agent stays on the plan's `base_url` origin. Add others it may visit, such as a separate login domain, with `allowed_origins: [https://login.example.com]`. Any other page navigation, whether from a click, a redirect or a script, is stopped (the browser stays on the current page) and reported as a finding. Scripts, images and fonts from other origins still load.

### Secrets

Plans list secret *names*; values live in your OS keychain (macOS Keychain, Windows Credential Manager, GNOME Keyring/KWallet).

```bash
test-arena secret set TEST_USER_PASSWORD     # prompts without echo
echo "$PASSWORD" | test-arena secret set TEST_USER_PASSWORD
```

The agent writes `{{TEST_USER_PASSWORD}}`; the value is filled in only when the action reaches the browser and is masked back to the placeholder in everything the model, logs and reports see. On CI or machines without a keychain, set `TESTARENA_SECRET_TEST_USER_PASSWORD` instead.

### Evidence

Each run gets a folder, `test-arena-runs/<timestamp>/` by default (`--out` to change it), with `report.html` (a single self-contained file with verdicts, findings, every step and embedded screenshots; open it in any browser or attach it to a bug), `report.json` (the same data for tools), and one screenshot per step per browser (`chromium/g01-s03.png` = goal 1, step 3). Console errors, uncaught exceptions, failed requests and 4xx/5xx responses are recorded with each step and shown to the agent. Screenshots show the page as it is, including any text typed into visible fields; password fields stay dotted.

## Repository layout

| Path | What it is |
| --- | --- |
| `crates/testarena-core` | Plans, agent loop, run orchestration |
| `crates/testarena-ai` | `ModelProvider` trait and providers (Anthropic, OpenAI-compatible, Ollama, scripted) |
| `crates/testarena-driver` | `BrowserDriver` trait and sidecar JSON-RPC client |
| `crates/testarena-cli` | The `test-arena` command |
| `driver/` | Playwright sidecar (TypeScript) |
| `apps/desktop/` | [Desktop app](apps/desktop/README.md) (Tauri 2 + React): open a plan, run it, see results |
| `examples/plans/` | Sample plans |
| `demo-app/` | [Demo shop with ten planted bugs](demo-app/README.md), for benchmarks and the e2e workflow |
| `docs/` | [PRD](docs/PRD.md) and [architecture](docs/ARCHITECTURE.md) |

## Contributing

Contributions are very welcome — see [CONTRIBUTING.md](CONTRIBUTING.md). Good places to start are issues labelled `good first issue`.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

The browser sidecar installs [axe-core](https://github.com/dequelabs/axe-core) (MPL-2.0) as an unmodified npm dependency; its license applies to its own files only.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Test-Arena by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
