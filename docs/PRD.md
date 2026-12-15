# Test-Arena product requirements

Dec 15, 2026

> Living version: [Test-Arena product requirements](https://claude.ai/artifact/KpAU8AYEX6M5Y58B8MJV6D). This file is a snapshot.

## Overview

Test-Arena is a free, open-source desktop app that tests a web app the way a human tester would, in several real browsers at once, and returns a bug report plus a reusable automated test.

**Problem.** Manual testing of web apps is slow and repetitive. Testers click through the same sign-up, checkout and settings flows on every release, and repeat them in Chrome, Firefox and Safari. Scripted tests (Playwright, Selenium, Cypress) help, but writing and maintaining selectors takes engineering time, and scripts only catch what someone thought to write.

**Why now.** AI models can now read a page, decide what to click and judge whether the result looks right. Commercial AI testing services exist, but most run in a vendor cloud, are paid per run, and often test only Chromium. Teams that want to test localhost or internal staging builds, keep data on their machine, or cover Firefox and WebKit have no good open-source option.

**One-line pitch.** Give it a URL and a goal in plain English; it tests like a human in every browser and hands back a bug report and a reusable test.

## Goals and non-goals

The MVP succeeds if a developer can run an AI-driven test of a real flow in Chrome and Firefox from their own machine, in under 10 minutes from install.

**Goals**

1. Run AI-driven exploratory and goal-based tests from plain-English instructions.
2. Test the same flow in multiple browser engines (Chromium, Firefox, WebKit) and report differences between them.
3. Run locally: test localhost and private staging URLs, with no Test-Arena cloud and no account.
4. Bring your own model: Claude, OpenAI or a local model via Ollama.
5. Produce evidence-backed bug reports (steps, screenshots, video, console and network logs).
6. Export successful runs as standard Playwright tests so teams own their tests.
7. Ship as an open-source desktop app plus a CLI for CI.

**Non-goals (for v1)**

- Native mobile apps (iOS/Android); mobile web viewports are in scope.
- Load or performance testing at scale.
- A hosted cloud service or paid plan.
- Replacing a full test-management tool (test case libraries, approvals, sign-off).
- Security penetration testing.

## Target users

The primary user is a developer on a small team with no dedicated QA; manual QA testers are a close second.

| Persona | Situation | What they need from Test-Arena |
| --- | --- | --- |
| Solo or small-team developer | Ships often, no QA person, tests by clicking around before release | A tester in a box: run key flows in every browser in minutes |
| Manual QA tester | Repeats the same regression flows every release, often in several browsers | Hand off repetitive flows, review evidence, file bugs fast |
| Agency / freelancer | Delivers client sites that must work in all major browsers | A cross-browser report to share with the client before launch |
| Open-source maintainer | Reviews contributor PRs that change UI | A CLI that checks key flows on every PR in CI |

## User stories

1. As a developer, I enter `http://localhost:3000` and the goal "Sign up, then log out and log back in", pick Chrome and Firefox, and get a pass/fail result per browser with screenshots.
2. As a developer, I click "Explore" and the agent clicks around my app for 5 minutes and reports anything broken: errors, dead links, failed requests, layout problems.
3. As a QA tester, I paste a user story or acceptance criteria and Test-Arena turns it into test goals I can review before running.
4. As a QA tester, I see a side-by-side comparison when the same step behaves differently in two browsers.
5. As a QA tester, I file a bug to GitHub Issues with steps, screenshots and logs in one click.
6. As a developer, I export a passing run as a Playwright test file and commit it to my repo.
7. As a maintainer, I run `test-arena run plan.yaml --browsers chromium,firefox` in CI and the job fails when a goal fails.
8. As a privacy-conscious user, I use a local model through Ollama so no page content leaves my machine.
9. As any user, I store test-account credentials once; they are kept in the OS keychain and never sent to the AI model in plain text.

## Functional requirements

The MVP covers test creation, multi-browser execution, AI agent, evidence and export; items marked Later shape the design but ship after v1.

| ID | Area | Requirement | Priority |
| --- | --- | --- | --- |
| F1 | Test creation | Create a test from a URL plus one or more plain-English goals | Must (MVP) |
| F2 | Test creation | Save tests as a human-readable plan file (YAML) that can be versioned in git | Must (MVP) |
| F3 | Test creation | Exploration mode: agent explores freely for a time or step budget | Must (MVP) |
| F4 | Test creation | Generate goals from pasted user stories or acceptance criteria | Later |
| F5 | Execution | Run a test in Chromium and Firefox, in parallel, headed or headless | Must (MVP) |
| F6 | Execution | WebKit (Safari engine) support | Should (MVP) |
| F7 | Execution | Viewport presets: desktop, tablet, phone | Should (MVP) |
| F8 | AI agent | Observe-act-verify loop using the accessibility tree, screenshots only when needed | Must (MVP) |
| F9 | AI agent | Pluggable model providers: Anthropic, OpenAI-compatible, Ollama | Must (MVP) |
| F10 | AI agent | Step and cost budget per run, with a hard stop | Must (MVP) |
| F11 | Checks | Capture console errors, failed network requests and uncaught exceptions | Must (MVP) |
| F12 | Checks | Accessibility scan with axe-core on each visited page | Should (MVP) |
| F13 | Checks | Cross-browser visual diff of the same step | Later |
| F14 | Results | Run report: verdict per goal per browser, steps, screenshots, logs | Must (MVP) |
| F15 | Results | Video and Playwright trace per run | Should (MVP) |
| F16 | Results | Run history stored locally, with a diff against the previous run | Should (MVP) |
| F17 | Export | Export a passing run as a Playwright TypeScript test | Should (MVP) |
| F18 | Export | File a bug to GitHub Issues or Jira | Later |
| F19 | Interfaces | Desktop app (Windows, macOS, Linux) | Must (MVP) |
| F20 | Interfaces | CLI with the same core, non-zero exit code on failure | Must (MVP) |
| F21 | Security | Store credentials in the OS keychain; mask them in logs and prompts | Must (MVP) |
| F22 | Extensibility | Plugin API for custom checks | Later |

## Non-functional requirements

Targets below are initial proposals for v1 and will be tuned after the first benchmark runs.

| Quality | Target |
| --- | --- |
| Privacy | No telemetry by default; nothing leaves the machine except calls to the model provider the user configured |
| Platforms | Windows 10+, macOS 13+, Ubuntu 22.04+ (x64 and arm64 where Tauri supports it) |
| Install | One installer per OS; first test running in under 10 minutes |
| Footprint | App idle under 150 MB RAM, excluding the browsers it drives |
| Parallelism | At least 3 browser sessions at once on an 8 GB laptop |
| Reliability | Same plan, same build: same verdict in at least 9 of 10 runs |
| Cost control | Per-run step and token budgets; cost estimate shown before and after a run |
| Accessibility | Desktop UI keyboard-navigable and screen-reader labelled |
| Licensing | MIT OR Apache-2.0; all dependencies license-compatible |

## Competitive landscape

AI testing agents already exist, mostly as paid cloud platforms; Test-Arena competes on being local-first, open source and truly multi-engine.

| Product | Type | Where it runs | Notes |
| --- | --- | --- | --- |
| [TestMu AI KaneAI](https://www.softwaretestinghelp.com/testmu-ai-review/) (formerly LambdaTest) | Commercial platform | Vendor cloud; Kane CLI drives local Chrome | Plans, writes, runs and self-heals tests from natural language |
| [QA.tech](https://qa.tech/blog/the-13-best-ai-testing-tools-in-2026) | Commercial platform | Vendor cloud | Autonomous exploratory and PR testing; web on Chromium |
| [BrowserStack AI](https://browserstack.com/test-platform/browserstack-ai) | Commercial platform | Vendor cloud | Natural-language tests across devices and browsers |
| [Momentic](https://momentic.ai/blog/browser-testing-tools) | Commercial platform | Vendor cloud | AI test authoring and exploration |
| [explorbot](https://github.com/testomatio/explorbot) | Open source | Local | AI agent for exploratory browser testing |
| Playwright + LLM scripts | DIY | Local | Flexible, but every team builds its own agent, reporting and UI |

**Differentiation**

- Local-first: tests localhost and private staging; data stays on the machine.
- Bring your own model, including fully local models.
- Chromium, Firefox and WebKit compared side by side, not Chromium only.
- Open source (MIT OR Apache-2.0), no per-run fees.
- Exports standard Playwright tests: no lock-in.

## Success metrics

Success for v1 is measured by whether real bugs get found and whether people keep using it; targets are proposals for the first six months after the public release.

| Metric | How measured | Target |
| --- | --- | --- |
| Bug detection | Planted bugs found in the Test-Arena demo app | 8 of 10 |
| False reports | Reported bugs that are not real, on the demo app | Under 10% |
| Time to first run | Install to first completed run, in user testing | Under 10 minutes |
| Run stability | Same verdict on repeated runs of an unchanged app | 9 of 10 |
| Adoption | GitHub stars and release downloads | 1,000 stars, 5,000 downloads |
| Community | Contributors with a merged PR | 20 |

## Roadmap

The MVP (Phase 1) is the first public milestone; each phase ends at a gate measured on the demo app with planted bugs.

```mermaid
flowchart LR
  p0["Phase 0: Foundation<br/>Cargo workspace, CI<br/>Rust to Playwright link<br/>One goal, one browser"]
  p1["Phase 1: MVP v0.1<br/>Goal tests in Chromium + Firefox<br/>Exploration mode<br/>Report with evidence<br/>CLI and desktop app"]
  p2["Phase 2: v0.2<br/>WebKit, accessibility scan<br/>Playwright export<br/>Run history, video, traces"]
  p3["Phase 3: v1.0<br/>GitHub and Jira filing<br/>Visual diff by browser<br/>Stories into goals, plugins<br/>Signed installers"]
  p0 -- "gate: demo flow passes" --> p1
  p1 -- "gate: 8 of 10 bugs found" --> p2
  p2 -- "gate: 9 of 10 stable runs" --> p3
  p3 -. "gate: public release" .-> done((v1.0))
```

Dates are not set yet; phases ship in order, and a phase starts only when the previous gate is met.

## Risks and open questions

The biggest risk is trust: an AI tester that reports false bugs or flips verdicts between runs will be abandoned quickly.

| Risk | Mitigation |
| --- | --- |
| Flaky or inconsistent AI verdicts | Low temperature, deterministic action set, verdicts backed by evidence, repeat-on-fail option |
| False bug reports | Every finding carries a screenshot and log; severity levels; user can mark false positives |
| Model cost per run | Accessibility tree before screenshots, step budgets, caching, cheaper model for simple steps |
| Credentials leaking to the model | Secrets stored in keychain, referenced as placeholders, filled by the driver, masked in logs |
| Playwright sidecar adds a Node dependency | Bundle a pinned Node runtime and browsers via the installer; evaluate WebDriver BiDi later |
| Fast-moving competition | Stay open, local-first and multi-engine; keep tests exportable |

**Open questions**

- [ ] Which model gives the best cost/accuracy for the default setup?
- [ ] Ship browsers inside the installer, or download on first run?
- [ ] YAML or TOML for plan files?
- [ ] How should verdicts be scored: pass/fail only, or a confidence value?
- [ ] Governance: who reviews and merges community PRs?
