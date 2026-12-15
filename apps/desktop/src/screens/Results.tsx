import { ArrowRight, FileText, FolderOpen, Play, SearchCheck } from "lucide-react";
import { useMemo, useState } from "react";
import { api } from "../lib/api";
import { dateTime, duration, ENGINE_LABEL, FINDING_LABEL, money, plural, SEVERITY_ORDER, VERDICT_LABEL } from "../lib/format";
import type { Engine, Finding, FindingKind, RunOutcome, RunReport } from "../types";
import { Badge, Banner, Button, cx, EmptyState, Panel, PanelHeader, SeverityBadge, StatusIcon, StatusPill } from "../ui";
import { GoalSheet } from "./GoalSheet";

export interface FindingRow {
  /** Browsers where the same finding came up, in report order. */
  engines: Engine[];
  goalIndex: number;
  finding: Finding;
}

/**
 * Every finding of a run, most severe first. The same finding (same kind,
 * message, severity and goal) in several browsers is one row.
 */
export function allFindings(report: RunReport): FindingRow[] {
  const rows: FindingRow[] = [];
  const byKey = new Map<string, FindingRow>();
  for (const b of report.browsers) {
    b.goals.forEach((g, goalIndex) => {
      for (const finding of g.findings) {
        const key = JSON.stringify([finding.kind, finding.severity ?? "", goalIndex, finding.message]);
        const row = byKey.get(key);
        if (row) {
          if (!row.engines.includes(b.engine)) row.engines.push(b.engine);
        } else {
          const fresh = { engines: [b.engine], goalIndex, finding };
          byKey.set(key, fresh);
          rows.push(fresh);
        }
      }
    });
  }
  const rank = (f: Finding) => (f.severity ? SEVERITY_ORDER[f.severity] : f.kind === "accessibility" ? 4 : 3);
  return rows.sort((a, b) => rank(a.finding) - rank(b.finding));
}

type Filter = "all" | "bug" | "errors" | "blocked_navigation" | "accessibility";
const FILTERS: { id: Filter; label: string; kinds: FindingKind[] }[] = [
  { id: "all", label: "All", kinds: ["bug", "page_error", "http_error", "blocked_navigation", "accessibility"] },
  { id: "bug", label: "Bugs", kinds: ["bug"] },
  { id: "errors", label: "Errors", kinds: ["page_error", "http_error"] },
  { id: "blocked_navigation", label: "Navigation", kinds: ["blocked_navigation"] },
  { id: "accessibility", label: "Accessibility", kinds: ["accessibility"] },
];

/** "All 12 goal results passed" or "3 of 12 goal results did not pass". */
export function overallLabel(report: RunReport): string {
  const results = report.browsers.flatMap((b) => b.goals);
  const bad = results.filter((g) => g.verdict !== "pass").length + report.browsers.filter((b) => b.error).length;
  if (bad === 0) return `All ${results.length} goal results passed`;
  return `${bad} of ${results.length} goal results did not pass`;
}

export function Results({ outcome, onRun }: { outcome: RunOutcome | null; onRun: () => void }) {
  const [open, setOpen] = useState<{ engine: Engine; goalIndex: number } | null>(null);
  const [filter, setFilter] = useState<Filter>("all");
  const findings = useMemo(() => (outcome ? allFindings(outcome.report) : []), [outcome]);

  if (!outcome) {
    return (
      <div className="mx-auto max-w-5xl px-2 py-6">
        <EmptyState
          icon={<SearchCheck size={20} />}
          title="No results yet"
          actions={
            <Button variant="primary" icon={<Play size={14} fill="currentColor" />} onClick={onRun}>
              Run the plan
            </Button>
          }
        >
          Run the plan to see a verdict for every goal in every browser, with the evidence behind it.
        </EmptyState>
      </div>
    );
  }

  const { report, run_dir, report_path } = outcome;
  const shown = findings.filter((r) => FILTERS.find((f) => f.id === filter)!.kinds.includes(r.finding.kind));
  const count = (f: (typeof FILTERS)[number]) => findings.filter((r) => f.kinds.includes(r.finding.kind)).length;
  const total = findings.reduce((n, r) => n + r.engines.length, 0);
  const broken = report.browsers.filter((b) => b.error);

  return (
    <div className="mx-auto max-w-6xl space-y-5 px-6 py-6">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <StatusPill status={report.passed ? "pass" : "fail"} label={overallLabel(report)} />
        <span className="text-xs text-faint">
          {dateTime(report.started_at)} · {duration(report.duration_secs)} · {report.model} ·{" "}
          <span title={`${report.usage.input_tokens} input / ${report.usage.output_tokens} output tokens`}>
            {plural(report.usage.calls, "model call")}, {money(report.cost_usd)}
          </span>
        </span>
        <div className="ml-auto flex gap-1">
          <Button size="sm" variant="ghost" icon={<FolderOpen size={14} />} onClick={() => api.openReport(run_dir)}>
            Run folder
          </Button>
          <Button size="sm" icon={<FileText size={14} />} onClick={() => api.openReport(report_path)}>
            Open HTML report
          </Button>
        </div>
      </div>

      {broken.map((b) => (
        <Banner key={b.engine} tone="error" title={`${ENGINE_LABEL[b.engine]} could not finish`}>
          {b.error}
        </Banner>
      ))}

      <ChangesPanel report={report} />

      <Panel aria-labelledby="matrix-title" className="overflow-hidden">
        <PanelHeader id="matrix-title" title="Goals" description="Select a result to see its steps and screenshots." />
        <div className="overflow-x-auto">
          <table className="w-full border-collapse text-sm">
            <thead>
              <tr className="bg-subtle text-left">
                <th scope="col" className="px-4 py-2 text-2xs font-medium tracking-wide text-faint uppercase">
                  Goal
                </th>
                {report.browsers.map((b) => (
                  <th key={b.engine} scope="col" className="w-36 px-3 py-2 text-2xs font-medium tracking-wide text-faint uppercase">
                    {ENGINE_LABEL[b.engine]}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody className="divide-y divide-line">
              {report.goals.map((goal, i) => {
                const reasons = report.browsers
                  .map((b) => ({ engine: b.engine, g: b.goals[i] }))
                  .filter(({ g }) => g && g.verdict !== "pass");
                const sameReason = reasons.length > 1 && reasons.every((r) => r.g.reason === reasons[0].g.reason);
                return (
                  <tr key={i} className="align-top">
                    <th scope="row" className="px-4 py-2.5 text-left font-normal">
                      <span className="flex gap-2">
                        <span className="w-4 shrink-0 text-right text-xs text-faint">{i + 1}</span>
                        <span className="min-w-0">
                          <span className="block font-medium">{goal}</span>
                          {sameReason ? (
                            <span className="block text-xs text-muted">{reasons[0].g.reason}</span>
                          ) : (
                            reasons.map(({ engine, g }) => (
                              <span key={engine} className="block text-xs text-muted">
                                <span className="text-faint">{ENGINE_LABEL[engine]}:</span> {g.reason}
                              </span>
                            ))
                          )}
                        </span>
                      </span>
                    </th>
                    {report.browsers.map((b) => {
                      const g = b.goals[i];
                      return (
                        <td key={b.engine} className="px-3 py-2">
                          {g ? (
                            <button
                              type="button"
                              onClick={() => setOpen({ engine: b.engine, goalIndex: i })}
                              aria-label={`${goal} in ${ENGINE_LABEL[b.engine]}: ${VERDICT_LABEL[g.verdict]}. Show steps`}
                              className="group inline-flex items-center gap-1 rounded-sm"
                            >
                              <StatusPill status={g.verdict} className="group-hover:brightness-95" />
                              <span className="text-2xs text-faint group-hover:text-muted">{g.steps.length}</span>
                            </button>
                          ) : (
                            <StatusPill status="error" label="Not run" />
                          )}
                        </td>
                      );
                    })}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </Panel>

      <Panel aria-labelledby="findings-title">
        <PanelHeader
          id="findings-title"
          title="Findings"
          description={
            "Bugs the agent reported and problems the run detected on its own" +
            (total > findings.length ? ` · ${total} across browsers` : "") +
            "."
          }
        />
        {findings.length === 0 ? (
          <p className="px-4 py-4 text-sm text-faint">Nothing found in this run.</p>
        ) : (
          <>
            <div role="group" aria-label="Filter findings" className="flex flex-wrap gap-1.5 border-b border-line px-4 py-2">
              {FILTERS.map((f) => {
                const n = count(f);
                if (f.id !== "all" && n === 0) return null;
                return (
                  <button
                    key={f.id}
                    type="button"
                    aria-pressed={filter === f.id}
                    onClick={() => setFilter(f.id)}
                    className={cx(
                      "inline-flex h-6 items-center gap-1.5 rounded-sm border px-2 text-xs transition-colors",
                      filter === f.id ? "border-accent bg-info-bg text-fg" : "border-line text-muted hover:bg-hover",
                    )}
                  >
                    {f.label}
                    <span className="text-faint">{n}</span>
                  </button>
                );
              })}
            </div>
            <ul className="divide-y divide-line">
              {shown.map(({ engines, goalIndex, finding }, i) => (
                <li key={i} className="flex items-start gap-3 px-4 py-2.5">
                  <span className="w-36 shrink-0 pt-0.5">
                    {finding.severity ? <SeverityBadge severity={finding.severity} /> : <Badge>{FINDING_LABEL[finding.kind]}</Badge>}
                  </span>
                  <span className="min-w-0 flex-1 text-sm break-words">{finding.message}</span>
                  <button
                    type="button"
                    onClick={() => setOpen({ engine: engines[0], goalIndex })}
                    className="inline-flex shrink-0 items-center gap-1 rounded-sm text-xs text-muted hover:text-accent"
                  >
                    {engines.length === report.browsers.length && engines.length > 1
                      ? "All browsers"
                      : engines.map((e) => ENGINE_LABEL[e]).join(", ")}{" "}
                    · goal {goalIndex + 1}, step {finding.step + 1}
                    <ArrowRight size={12} aria-hidden="true" />
                  </button>
                </li>
              ))}
            </ul>
          </>
        )}
      </Panel>

      {open && (
        <GoalSheet
          outcome={outcome}
          engine={open.engine}
          goalIndex={open.goalIndex}
          onClose={() => setOpen(null)}
        />
      )}
    </div>
  );
}

function ChangesPanel({ report }: { report: RunReport }) {
  const c = report.changes;
  if (!c) return null;
  const n = c.verdicts.length + c.new_findings.length + c.gone_findings.length;
  if (n === 0) {
    return (
      <p className="text-xs text-faint">
        No changes since the previous run ({dateTime(c.previous_started_at)}).
      </p>
    );
  }
  return (
    <Panel aria-labelledby="changes-title">
      <PanelHeader
        id="changes-title"
        title={`${plural(n, "change")} since the previous run`}
        description={dateTime(c.previous_started_at)}
      />
      <ul className="divide-y divide-line text-sm">
        {c.verdicts.map((v, i) => (
          <li key={`v${i}`} className="flex items-center gap-2 px-4 py-2">
            <span className="w-20 shrink-0 text-xs text-faint">{ENGINE_LABEL[v.engine]}</span>
            <span className="min-w-0 flex-1 truncate">{v.goal}</span>
            {v.before ? <StatusIcon status={v.before} size={14} /> : <span className="text-xs text-faint">new</span>}
            <ArrowRight size={12} className="text-faint" aria-label="became" />
            <StatusPill status={v.after} />
          </li>
        ))}
        {c.new_findings.map((f, i) => (
          <li key={`n${i}`} className="flex items-start gap-2 px-4 py-2">
            <span className="w-20 shrink-0 text-xs text-faint">{ENGINE_LABEL[f.engine]}</span>
            <Badge className="border-fail/30 text-fail">new</Badge>
            <span className="min-w-0 flex-1">{f.message}</span>
          </li>
        ))}
        {c.gone_findings.map((f, i) => (
          <li key={`g${i}`} className="flex items-start gap-2 px-4 py-2">
            <span className="w-20 shrink-0 text-xs text-faint">{ENGINE_LABEL[f.engine]}</span>
            <Badge className="border-pass/30 text-pass">gone</Badge>
            <span className="min-w-0 flex-1 text-muted line-through decoration-faint">{f.message}</span>
          </li>
        ))}
      </ul>
    </Panel>
  );
}
