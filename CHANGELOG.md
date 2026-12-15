# Changelog

All notable changes to Test-Arena. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/)
and the project uses [Semantic Versioning](https://semver.org/). `scripts/release.sh <version>` turns the
Unreleased section into a release; the release workflow uses that section as the GitHub release notes.

## [Unreleased]

First public release.

### Added

- Plans in YAML: goals in plain language, browsers, viewport presets, origin allow-list, secrets, cost and step budgets.
- AI agent loop with Anthropic, OpenAI-compatible and Ollama providers, plus a scripted provider for tests.
- Chromium, Firefox and WebKit in parallel through a Playwright sidecar, with element refs and iframe support.
- Evidence: a screenshot per step, page errors, HTTP 5xx, blocked navigations, optional video and Playwright traces.
- Exploration mode that looks for bugs without fixed goals.
- axe-core accessibility scan per page (WCAG 2.1 A/AA).
- `report.json` and a self-contained `report.html`; run history in SQLite with changes since the last run.
- Export a passing run as a Playwright TypeScript test.
- Cost estimate before a run and a hard cost cap during it.
- Desktop app (Tauri) to open plans, run them and read results.
- `test-arena run --browsers` to run a plan in a subset of its browsers.
- Releases: CLI archives for Linux, macOS and Windows, desktop installers, checksums, SBOM, build provenance,
  installers (`install.sh`, `install.ps1`), Homebrew formula and an npm wrapper.

### Security

- Bundled SQLite updated to 3.54.1 (RUSTSEC-2026-0459); `cargo deny` checks licenses and advisories.
