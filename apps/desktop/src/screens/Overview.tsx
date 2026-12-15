import { Globe, KeyRound, Lock, Target } from "lucide-react";
import { ENGINE_LABEL, plural, viewportLabel } from "../lib/format";
import type { Plan } from "../types";
import { Badge, Panel, PanelHeader, Stat } from "../ui";
import type { RunSettings } from "./PlanScreen";

function origin(url: string): string {
  try {
    return new URL(url).origin;
  } catch {
    return url;
  }
}

export function Overview({ plan, path, settings }: { plan: Plan; path: string; settings: RunSettings }) {
  const explore = plan.mode === "explore";
  return (
    <div className="mx-auto max-w-5xl space-y-5 px-6 py-6">
      <dl className="grid grid-cols-2 gap-x-8 gap-y-4 rounded-lg border border-line bg-surface px-5 py-4 md:grid-cols-4">
        <Stat label="Site" value={<span className="font-mono text-sm">{plan.base_url}</span>} />
        <Stat
          label="Browsers"
          value={settings.browsers.map((b) => ENGINE_LABEL[b]).join(", ")}
          hint={settings.browsers.length !== plan.browsers.length ? `plan: ${plural(plan.browsers.length, "browser")}` : undefined}
        />
        <Stat label="Model" value={plan.model ?? "not set"} hint={plan.model ? undefined : "add `model:` to the plan"} />
        <Stat
          label="Model cost"
          value={
            plan.estimated_max_cost_usd === null
              ? "Unknown"
              : plan.estimated_max_cost_usd === 0
                ? "Free"
                : `Up to ≈ $${plan.estimated_max_cost_usd.toFixed(2)}`
          }
          hint={
            plan.budget.max_cost_usd !== null
              ? `Stops at $${plan.budget.max_cost_usd.toFixed(2)}`
              : `${plural(plan.max_model_calls, "model call")} at most`
          }
        />
      </dl>

      <Panel aria-labelledby="goals-title">
        <PanelHeader
          id="goals-title"
          title={explore ? "Focus areas" : "Goals"}
          description={
            explore
              ? "Exploration mode: the agent looks for bugs around each area."
              : "Worked through in order, in every browser, sharing one step budget."
          }
          actions={<Badge>{plural(plan.budget.max_steps, "step")} per browser</Badge>}
        />
        <ol className="divide-y divide-line">
          {plan.goals.map((g, i) => (
            <li key={i} className="flex gap-3 px-4 py-2.5">
              <span className="w-5 shrink-0 pt-px text-right text-xs font-medium text-faint">{i + 1}</span>
              <span className="text-sm">{g}</span>
            </li>
          ))}
        </ol>
      </Panel>

      <div className="grid gap-5 md:grid-cols-2">
        <Panel aria-labelledby="scope-title">
          <PanelHeader id="scope-title" title="Scope" description="The agent cannot leave these origins." />
          <ul className="space-y-1.5 px-4 py-3 text-sm">
            <li className="flex items-center gap-2">
              <Globe size={14} className="text-faint" aria-hidden="true" />
              <span className="font-mono text-xs">{origin(plan.base_url)}</span>
            </li>
            {plan.allowed_origins.map((o) => (
              <li key={o} className="flex items-center gap-2">
                <Lock size={14} className="text-faint" aria-hidden="true" />
                <span className="font-mono text-xs">{o}</span>
              </li>
            ))}
            <li className="flex items-center gap-2 pt-1 text-xs text-faint">
              <Target size={14} aria-hidden="true" />
              Viewport {viewportLabel(plan.viewport)}
              {settings.viewport !== "plan" && ` (this run: ${settings.viewport})`}
            </li>
          </ul>
        </Panel>
        <Panel aria-labelledby="secrets-title">
          <PanelHeader
            id="secrets-title"
            title="Secrets"
            description="Values come from the OS keychain or TESTARENA_SECRET_* and are masked everywhere."
          />
          {plan.secrets.length === 0 ? (
            <p className="px-4 py-3 text-sm text-faint">This plan uses no secrets.</p>
          ) : (
            <ul className="flex flex-wrap gap-1.5 px-4 py-3">
              {plan.secrets.map((s) => (
                <li key={s}>
                  <Badge className="gap-1 font-mono">
                    <KeyRound size={12} aria-hidden="true" />
                    {s}
                  </Badge>
                </li>
              ))}
            </ul>
          )}
        </Panel>
      </div>
      <p className="text-xs break-all text-faint">{path}</p>
    </div>
  );
}
