# Demo shop

A tiny web app with [ten planted bugs](BUGS.md), used to benchmark Test-Arena and in the `e2e` workflow. It has no dependencies.

```bash
node demo-app/server.mjs        # http://localhost:3000 (PORT=4000 to change)
test-arena run demo-app/plans/explore.yaml
```

- `plans/explore.yaml`: let a real model explore the shop and see how many bugs it finds.
- `plans/e2e.yaml` with `plans/e2e.script.json`: a scripted run used in CI, so the whole pipeline (sidecar, agent loop, findings, reports) is tested without a model or API key.
