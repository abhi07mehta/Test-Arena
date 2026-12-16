# Progress and backlog

Work top to bottom. Phase gates are defined in [PRD.md](PRD.md#roadmap).

## Phase 0: Foundation

- [x] Cargo workspace, CI on Linux/macOS/Windows
- [x] Plan format (YAML) with validation
- [x] `ModelProvider` and `BrowserDriver` traits, agent loop with tests
- [x] Playwright sidecar (launch, goto, observe, act, close)
- [x] CLI: `init`, `validate`, `run` (smoke), `doctor`

## Phase 1: MVP v0.1

- [x] Anthropic provider: prompt builder, decision parser, Messages API client
- [x] OpenAI-compatible provider (also covers many hosted and local servers)
- [x] Ollama provider (local models)
- [x] Element refs: sidecar tags interactive elements and returns a compact snapshot with refs (`e1`, `e2`…); `page.act` resolves refs
- [x] Wire the agent loop into `test-arena run`: provider from the plan's `model`, API key from env var, one goal after another
- [x] Run every browser in parallel (one tokio task per engine) and print a per-goal, per-browser summary
- [x] Secrets: `test-arena secret set NAME` stores in OS keychain (`keyring`); `{{NAME}}` placeholders filled by the driver; masked in logs and prompts
- [x] Origin allow-list: block navigation outside the plan's origins and record it as a finding
- [x] Evidence: screenshot per step, console/network events, saved under a run folder
- [x] Run report: `report.json` + self-contained `report.html`
- [x] Exploration mode (`mode: explore` with a step budget) that reports anything broken
- [x] Demo app with planted bugs (`demo-app/`) and an `e2e.yml` workflow that runs it with a scripted provider
- [x] Desktop app skeleton (Tauri 2 + React): open a plan, run it, show the report
- [x] Release workflow: CLI binaries for Linux/macOS/Windows on tag `v*`
- [x] Cost budget (PRD F10): count tokens per model call, estimate cost from a price table, stop at `budget.max_cost_usd`, show cost in the report and summary
- [x] Viewport presets (PRD F7): `viewport: desktop | tablet | phone` in plans

## Phase 2: v0.2

- [x] WebKit in CI and docs
- [x] axe-core accessibility scan per page
- [x] Export a passing run as a Playwright TypeScript test
- [x] SQLite run history and "what changed since last run"
- [x] Video and Playwright trace per run

## Phase 3: Production readiness

Owner request (2026-12-15): production-grade look and feel, Addy Osmani's agent-skills as the engineering workflow,
release workflows that scale, and a local CI gate to save GitHub Actions minutes.

- [x] Vendor addyosmani/agent-skills into `.claude/` (pinned, MIT) and adopt them in `CLAUDE.md`
- [x] Local CI gate (`scripts/ci-local.sh --report` posts a `local-ci` status); GitHub CI on main/nightly/label only
- [x] Dependency policy: `cargo deny` (licenses, RustSec advisories, sources); driver lockfile
- [x] Hardened releases: SBOM, provenance attestations, checksums, signing hooks, Dependabot, changelog
- [x] Distribution: install script, Homebrew formula, npm wrapper, desktop installers
- [x] Design system and spec (`docs/DESIGN.md`)
- [x] Desktop app redesign: app shell, live progress, run history, evidence viewer
- [x] HTML report redesign on the same design system
- [x] Skill-driven audit (security, accessibility, performance, code review) and fixes

## Phase 4: Persona-based testing

Owner request (2026-12-16): run the same goals as different kinds of users. A plan lists `personas` (built-in ids or
custom `{name, description}`); every goal runs once per browser × persona, each pair in its own browser session, and
the report compares them.

- [x] Core: `personas` in plans, persona in the agent prompt, a lane per browser × persona, JSON/HTML report, history,
      cost estimate, CLI output, docs
- [ ] Desktop app: persona lanes in live runs and results, persona picker in run options
- [ ] Keyboard-only persona (needs the driver to report focus and the agent to be limited to keys)
- [ ] Persona-level summary in the report (which personas struggle where) and stability across repeated runs

## Questions for the owner

- **Phase gates need real model runs.** The PRD gates (8 of 10 planted bugs found, 9 of 10 stable verdicts) can only be measured with a real model. CI and these sessions have no API key and must not spend money. Which model and budget should be used? A suggestion: run `demo-app/plans/explore.yaml` 10 times with `anthropic/claude-sonnet-5-5` and `budget.max_cost_usd`, then score the reports against `demo-app/BUGS.md`.
- **Low temperature (PRD risk table).** Current Claude models reject `temperature`, so the Anthropic provider no longer sends it. Stability has to come from the prompt, the fixed action set and evidence-backed verdicts. Is that acceptable, or should the gate include a repeat-on-fail option?
- **axe-core is MPL-2.0.** It is installed as an unmodified npm dependency of the sidecar, which the MPL allows alongside MIT/Apache code. Confirm that this is fine for releases.

- **Release accounts and secrets.** Signing and publishing steps are ready but skip themselves until the secrets in
  `docs/RELEASING.md` exist: an Apple Developer ID (99 USD/year) for macOS signing and notarization, a Windows
  code-signing certificate, an npm token for the `test-arena` package (the name is free today), and a
  `abhi07mehta/homebrew-test-arena` tap repo with a token. Which of these do you want?
- **First release tag.** Everything is in place for `scripts/release.sh 0.1.0-rc.1`. Say when you want the first
  (pre-)release cut.

## Log

| Date | Item | Link |
| --- | --- | --- |
| 2026-12-15 | Phase 0 foundation | [db4e8ba](https://github.com/abhi07mehta/Test-Arena/commit/db4e8ba) |
| 2026-12-15 | Anthropic provider | [#1](https://github.com/abhi07mehta/Test-Arena/pull/1) |
| 2026-12-15 | OpenAI-compatible provider | [#2](https://github.com/abhi07mehta/Test-Arena/pull/2) |
| 2026-12-15 | Ollama provider | [#3](https://github.com/abhi07mehta/Test-Arena/pull/3) |
| 2026-12-15 | Element refs | [#4](https://github.com/abhi07mehta/Test-Arena/pull/4) |
| 2026-12-15 | Wire the agent loop | [#5](https://github.com/abhi07mehta/Test-Arena/pull/5) |
| 2026-12-15 | Run every browser in parallel | [#6](https://github.com/abhi07mehta/Test-Arena/pull/6) |
| 2026-12-15 | Secrets | [#7](https://github.com/abhi07mehta/Test-Arena/pull/7) |
| 2026-12-15 | Origin allow-list | [#8](https://github.com/abhi07mehta/Test-Arena/pull/8) |
| 2026-12-15 | Evidence | [#9](https://github.com/abhi07mehta/Test-Arena/pull/9) |
| 2026-12-15 | Run report | [#10](https://github.com/abhi07mehta/Test-Arena/pull/10) |
| 2026-12-15 | Exploration mode | [#11](https://github.com/abhi07mehta/Test-Arena/pull/11) |
| 2026-12-15 | Demo app with planted bugs | [#12](https://github.com/abhi07mehta/Test-Arena/pull/12) |
| 2026-12-15 | Desktop app skeleton | [#13](https://github.com/abhi07mehta/Test-Arena/pull/13) |
| 2026-12-15 | Release workflow | [#14](https://github.com/abhi07mehta/Test-Arena/pull/14) |
| 2026-12-15 | Cost budget | [#15](https://github.com/abhi07mehta/Test-Arena/pull/15) |
| 2026-12-15 | Viewport presets | [#15](https://github.com/abhi07mehta/Test-Arena/pull/15) |
| 2026-12-15 | WebKit in CI | [#16](https://github.com/abhi07mehta/Test-Arena/pull/16) |
| 2026-12-15 | axe-core accessibility scan | [#16](https://github.com/abhi07mehta/Test-Arena/pull/16) |
| 2026-12-15 | Playwright test export | [#16](https://github.com/abhi07mehta/Test-Arena/pull/16) |
| 2026-12-15 | Run history | [#17](https://github.com/abhi07mehta/Test-Arena/pull/17) |
| 2026-12-15 | Video and traces | [#17](https://github.com/abhi07mehta/Test-Arena/pull/17) |
| 2026-12-15 | agent-skills, local CI gate, cargo deny | [#18](https://github.com/abhi07mehta/Test-Arena/pull/18) |
| 2026-12-15 | Hardened releases and distribution | [#19](https://github.com/abhi07mehta/Test-Arena/pull/19) |
| 2026-12-15 | Design system and desktop app redesign | [#27](https://github.com/abhi07mehta/Test-Arena/pull/27) |
| 2026-12-15 | HTML report redesign | [#28](https://github.com/abhi07mehta/Test-Arena/pull/28) |
| 2026-12-16 | Skill-driven audit and fixes | [#29](https://github.com/abhi07mehta/Test-Arena/pull/29) |
| 2026-12-16 | Persona-based testing: core | [#30](https://github.com/abhi07mehta/Test-Arena/pull/30) |
