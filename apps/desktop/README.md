# Test-Arena desktop app

The desktop app is built with [Tauri 2](https://tauri.app) (Rust backend) and a TypeScript/React UI. It is planned for **Phase 1** and will call the same `testarena-core` crate as the CLI.

Planned screens:

- **Plans** — create and edit YAML plans with goals, browsers and budgets
- **Run** — live view of each browser's steps, side by side
- **Report** — verdicts per goal and browser, findings with screenshots and logs, cross-browser differences
- **Settings** — model providers, API keys and secrets (stored in the OS keychain)

Want to help build it? Look for issues labelled `area: desktop`.
