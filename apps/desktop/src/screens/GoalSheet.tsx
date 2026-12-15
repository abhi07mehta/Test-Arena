import { CircleAlert, Image, ImageOff } from "lucide-react";
import { useState } from "react";
import { describe, ENGINE_LABEL, FINDING_LABEL, plural, VERDICT_LABEL } from "../lib/format";
import { useScreenshot } from "../lib/useScreenshot";
import type { Engine, RunOutcome, Step } from "../types";
import { Badge, Banner, Button, cx, SeverityBadge, Sheet, StatusPill } from "../ui";

export function GoalSheet({
  outcome,
  engine,
  goalIndex,
  onClose,
}: {
  outcome: RunOutcome;
  engine: Engine;
  goalIndex: number;
  onClose: () => void;
}) {
  const browser = outcome.report.browsers.find((b) => b.engine === engine);
  const goal = browser?.goals[goalIndex];
  if (!browser || !goal) return null;
  return (
    <Sheet
      open
      onOpenChange={(o) => !o && onClose()}
      title={goal.goal}
      description={`${ENGINE_LABEL[engine]} · goal ${goalIndex + 1} · ${plural(goal.steps.length, "step")}`}
    >
      <div className="space-y-4 px-5 py-4">
        <div className="flex items-start gap-3">
          <StatusPill status={goal.verdict} />
          <p className="min-w-0 flex-1 pt-0.5 text-sm text-muted">{goal.reason}</p>
        </div>
        {goal.findings.length > 0 && (
          <section aria-labelledby="sheet-findings">
            <h3 id="sheet-findings" className="mb-1.5 text-2xs font-medium tracking-wide text-faint uppercase">
              Findings
            </h3>
            <ul className="divide-y divide-line rounded-lg border border-line">
              {goal.findings.map((f, i) => (
                <li key={i} className="flex items-start gap-2 px-3 py-2 text-sm">
                  {f.severity ? <SeverityBadge severity={f.severity} /> : <Badge>{FINDING_LABEL[f.kind]}</Badge>}
                  <span className="min-w-0 flex-1 break-words">{f.message}</span>
                  <a href={`#step-${f.step}`} className="shrink-0 text-xs text-muted hover:text-accent">
                    step {f.step + 1}
                  </a>
                </li>
              ))}
            </ul>
          </section>
        )}
        {goal.steps.length === 0 ? (
          <Banner tone="warn" title="No steps were taken">
            {VERDICT_LABEL[goal.verdict]}: {goal.reason}
          </Banner>
        ) : (
          <section aria-labelledby="sheet-steps">
            <h3 id="sheet-steps" className="mb-1.5 text-2xs font-medium tracking-wide text-faint uppercase">
              Steps
            </h3>
            <ol className="relative space-y-3 before:absolute before:top-3 before:bottom-3 before:left-[11px] before:w-px before:bg-line">
              {goal.steps.map((s) => (
                <StepItem key={s.index} step={s} runDir={outcome.run_dir} />
              ))}
            </ol>
          </section>
        )}
      </div>
    </Sheet>
  );
}

function StepItem({ step, runDir }: { step: Step; runDir: string }) {
  const [show, setShow] = useState(false);
  const shot = useScreenshot(runDir, step.screenshot, show);
  const { title, detail } = describe(step.decision);
  const tone =
    !step.ok ? "border-fail text-fail" : step.decision.decision === "report" ? "border-warn text-warn" : "border-line-strong text-muted";
  return (
    <li id={`step-${step.index}`} className="relative flex scroll-mt-4 gap-3">
      <span
        className={cx(
          "relative z-10 flex size-6 shrink-0 items-center justify-center rounded-full border bg-bg text-2xs font-semibold",
          tone,
        )}
      >
        {step.index + 1}
      </span>
      <div className="min-w-0 flex-1 pb-1">
        <p className="text-sm font-medium break-words">{title}</p>
        {detail && <p className="text-sm break-words text-muted">{detail}</p>}
        <p className="mt-0.5 truncate font-mono text-2xs text-faint" title={step.url}>
          {step.title ? `${step.title} · ` : ""}
          {step.url}
        </p>
        {step.error && (
          <p className="mt-1 flex gap-1.5 text-xs text-fail">
            <CircleAlert size={12} className="mt-0.5 shrink-0" aria-hidden="true" />
            {step.error}
          </p>
        )}
        {step.screenshot && (
          <div className="mt-1.5">
            <Button
              size="sm"
              variant="ghost"
              className="-ml-2"
              icon={<Image size={14} />}
              aria-expanded={show}
              onClick={() => setShow((v) => !v)}
            >
              {show ? "Hide screenshot" : "Screenshot"}
            </Button>
            {show && (
              <div className="mt-1 overflow-hidden rounded-md border border-line bg-subtle">
                {shot ? (
                  <img src={shot} alt={`Page before step ${step.index + 1}`} className="block w-full" />
                ) : (
                  <div className="flex h-40 items-center justify-center text-faint">
                    <ImageOff size={18} aria-hidden="true" />
                    <span className="sr-only">Loading the screenshot</span>
                  </div>
                )}
              </div>
            )}
          </div>
        )}
      </div>
    </li>
  );
}
