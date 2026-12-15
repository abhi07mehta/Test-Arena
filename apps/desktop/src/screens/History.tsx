import { History as HistoryIcon } from "lucide-react";
import { ago, dateTime, money } from "../lib/format";
import type { RunRow } from "../types";
import { cx, EmptyState, Panel, Skeleton, StatusPill } from "../ui";

export function History({
  runs,
  current,
  onOpen,
}: {
  runs: RunRow[] | null;
  current: string | null;
  onOpen: (runDir: string) => void;
}) {
  if (runs === null) {
    return (
      <div className="mx-auto max-w-5xl space-y-2 px-6 py-6" aria-busy="true" aria-label="Loading the history">
        <Skeleton className="h-9 w-full" />
        <Skeleton className="h-9 w-full" />
        <Skeleton className="h-9 w-full" />
      </div>
    );
  }
  if (runs.length === 0) {
    return (
      <div className="mx-auto max-w-5xl px-2 py-6">
        <EmptyState icon={<HistoryIcon size={20} />} title="No runs yet">
          Every run of this plan is kept in <code>test-arena-runs/</code> next to it, so you can compare results over time.
        </EmptyState>
      </div>
    );
  }
  return (
    <div className="mx-auto max-w-5xl px-6 py-6">
      <Panel className="overflow-hidden">
        <table className="w-full border-collapse text-sm">
          <caption className="sr-only">Runs of this plan, newest first</caption>
          <thead>
            <tr className="bg-subtle text-left text-2xs font-medium tracking-wide text-faint uppercase">
              <th scope="col" className="px-4 py-2 font-medium">
                Started
              </th>
              <th scope="col" className="px-3 py-2 font-medium">
                Result
              </th>
              <th scope="col" className="px-3 py-2 font-medium">
                Model
              </th>
              <th scope="col" className="px-3 py-2 text-right font-medium">
                Cost
              </th>
              <th scope="col" className="px-4 py-2">
                <span className="sr-only">Open</span>
              </th>
            </tr>
          </thead>
          <tbody className="divide-y divide-line">
            {runs.map((r) => {
              const active = r.run_dir === current;
              return (
                <tr key={r.id} className={cx("transition-colors hover:bg-hover", active && "bg-info-bg/50")}>
                  <td className="px-4 py-2">
                    <span className="font-medium" title={dateTime(r.started_at)}>
                      {ago(r.started_at)}
                    </span>
                    <span className="ml-2 text-xs text-faint">{dateTime(r.started_at)}</span>
                  </td>
                  <td className="px-3 py-2">
                    <StatusPill status={r.passed ? "pass" : "fail"} label={r.passed ? "Passed" : "Failed"} />
                  </td>
                  <td className="max-w-56 truncate px-3 py-2 text-muted" title={r.model}>
                    {r.model}
                  </td>
                  <td className="px-3 py-2 text-right text-muted">{money(r.cost_usd)}</td>
                  <td className="px-4 py-2 text-right">
                    {active ? (
                      <span className="text-xs text-faint">Showing</span>
                    ) : (
                      <button
                        type="button"
                        onClick={() => onOpen(r.run_dir)}
                        className="rounded-sm text-xs font-medium text-accent hover:underline"
                      >
                        Open<span className="sr-only"> the run from {dateTime(r.started_at)}</span>
                      </button>
                    )}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </Panel>
    </div>
  );
}
