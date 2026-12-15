# Test-Arena desktop app

A [Tauri 2](https://tauri.app) app with a React UI. It runs plans with the same `testarena-core` as the CLI: open a plan file, run it in all its browsers, see verdicts per goal and browser plus findings, and open the full `report.html`.

Runs are saved next to the plan, in `test-arena-runs/<timestamp>/`.

## Develop

Requirements: everything the CLI needs (Rust, Node 20+, the built sidecar in `driver/dist`), plus [Tauri's system dependencies](https://tauri.app/start/prerequisites/) (on Debian/Ubuntu: `libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf libxdo-dev`).

```bash
cd apps/desktop
npm install
npm run tauri dev      # app with hot reload
npm run tauri build    # installers in src-tauri/target/release/bundle/
```

The app finds the sidecar in `driver/dist/index.js` above the plan's folder, the working directory or the app itself; set `TESTARENA_DRIVER` (and `TESTARENA_NODE` for the Node binary) to override. API keys and plan secrets come from environment variables or the OS keychain (`test-arena secret set ANTHROPIC_API_KEY`), since apps started from the desktop do not inherit your shell environment.

`src-tauri` is a Cargo workspace of its own so that the CLI workspace and its CI do not need WebKit.

## Next

- Live progress per browser while a run is going
- Plan editor (goals, browsers, budget)
- Settings: model providers, API keys and secrets
- Report screen inside the app with screenshots and steps
