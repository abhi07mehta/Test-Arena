import { CircleAlert, ImageOff } from "lucide-react";
import { useEffect, useState } from "react";
import { completion, type Lane, type LiveRun } from "../lib/live";
import { duration, ENGINE_LABEL } from "../lib/format";
import { useScreenshot } from "../lib/useScreenshot";
import { cx, Panel, StatusIcon, type Status } from "../ui";

function useNow(ms = 1000) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(t);
  }, [ms]);
  return now;
}

export function LiveRunView({ live }: { live: LiveRun }) {
  const now = useNow();
  const { done, total } = completion(live);
  const pct = total === 0 ? 0 : Math.round((done / total) * 100);
  return (
    <div className="mx-auto max-w-6xl space-y-5 px-6 py-6">
      <div>
        <div className="flex items-baseline justify-between gap-4">
          <h2 className="text-base font-semibold">
            Running in {live.lanes.map((l) => ENGINE_LABEL[l.engine]).join(", ")}
          </h2>
          <span className="text-xs text-faint">{duration((now - live.startedAt) / 1000)}</span>
        </div>
        <div
          role="progressbar"
          aria-label="Goals finished"
          aria-valuemin={0}
          aria-valuemax={total}
          aria-valuenow={done}
          className="mt-2 h-1.5 overflow-hidden rounded-full bg-hover"
        >
          <div className="h-full rounded-full bg-accent transition-[width] duration-300" style={{ width: `${pct}%` }} />
        </div>
        <p className="mt-1.5 text-xs text-faint" aria-live="polite">
          {done} of {total} goal results in
        </p>
      </div>
      <div
        className={cx(
          "grid gap-4",
          live.lanes.length > 1 && "lg:grid-cols-2",
          live.lanes.length > 2 && "xl:grid-cols-3",
        )}
      >
        {live.lanes.map((lane) => (
          <LaneCard key={lane.engine} lane={lane} goals={live.goals} runDir={live.runDir} />
        ))}
      </div>
    </div>
  );
}

function laneStatus(l: Lane): Status {
  if (l.status === "error") return "error";
  if (l.status === "waiting") return "waiting";
  if (l.status === "running") return "running";
  return l.verdicts.every((v) => v === "pass") ? "pass" : "fail";
}

function LaneCard({ lane, goals, runDir }: { lane: Lane; goals: string[]; runDir: string | null }) {
  const last = lane.steps[lane.steps.length - 1];
  const shot = useScreenshot(runDir, last?.screenshot ?? null);
  const status = laneStatus(lane);
  return (
    <Panel aria-label={`${ENGINE_LABEL[lane.engine]} progress`} className="flex flex-col overflow-hidden">
      <header className="flex h-11 items-center gap-2 border-b border-line px-4">
        <StatusIcon status={status} />
        <h3 className="text-sm font-semibold">{ENGINE_LABEL[lane.engine]}</h3>
        <span className="ml-auto text-xs text-faint">
          {lane.status === "waiting"
            ? "Starting…"
            : lane.goalIndex !== null
              ? `Goal ${lane.goalIndex + 1} of ${goals.length}`
              : lane.status === "done"
                ? "Finished"
                : `${lane.verdicts.filter((v) => v !== null).length} of ${goals.length} done`}
        </span>
      </header>
      <div className="relative aspect-[16/10] border-b border-line bg-subtle">
        {shot ? (
          <img
            src={shot}
            alt={`${ENGINE_LABEL[lane.engine]}: ${last?.title || "current page"}`}
            className="size-full object-cover object-top"
          />
        ) : (
          <div className="flex size-full items-center justify-center text-faint">
            <ImageOff size={20} aria-hidden="true" />
            <span className="sr-only">No screenshot yet</span>
          </div>
        )}
        {last && (
          <div className="absolute inset-x-0 bottom-0 truncate bg-black/60 px-3 py-1 font-mono text-2xs text-white">
            {last.url}
          </div>
        )}
      </div>
      {lane.error && (
        <p className="flex gap-2 border-b border-line bg-fail-bg px-4 py-2 text-xs text-fail">
          <CircleAlert size={14} className="mt-px shrink-0" aria-hidden="true" />
          {lane.error}
        </p>
      )}
      <ol className="divide-y divide-line" aria-label="Goals">
        {goals.map((g, i) => {
          const v = lane.verdicts[i];
          const s: Status = v ?? (lane.goalIndex === i ? "running" : "waiting");
          return (
            <li key={i} className={cx("flex items-start gap-2 px-4 py-2", lane.goalIndex === i && "bg-hover/60")}>
              <StatusIcon status={s} size={14} className="mt-0.5" />
              <span className="min-w-0 flex-1">
                <span className="block truncate text-xs font-medium">{g}</span>
                {lane.reasons[i] && v !== "pass" && (
                  <span className="block truncate text-2xs text-faint">{lane.reasons[i]}</span>
                )}
              </span>
            </li>
          );
        })}
      </ol>
      {last && (
        <p className="truncate border-t border-line px-4 py-2 text-2xs text-muted" title={last.summary}>
          Step {last.step + 1}: {last.summary}
        </p>
      )}
    </Panel>
  );
}
