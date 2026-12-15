# test-arena (npm)

Runs the [Test-Arena](https://github.com/abhi07mehta/Test-Arena) CLI: AI-driven, local-first testing of web apps in
Chromium, Firefox and WebKit.

```bash
npx test-arena doctor
npx test-arena init my-plan.yaml
npx test-arena run my-plan.yaml
```

The first run downloads the matching release for your OS and CPU from GitHub, checks it against the release's
`SHA256SUMS`, and unpacks it into `~/.cache/test-arena/<version>` (`%LOCALAPPDATA%\test-arena` on Windows;
set `TEST_ARENA_HOME` to change it). Nothing runs at `npm install` time. Requires Node.js 20+.
