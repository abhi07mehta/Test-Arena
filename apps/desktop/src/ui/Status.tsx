import { CircleAlert, CircleCheck, CircleDashed, CircleSlash, CircleX } from "lucide-react";
import type { Severity, Verdict } from "../types";
import { cx } from "./cx";
import { Spinner } from "./Spinner";

export type Status = Verdict | "running" | "waiting" | "error";

const STYLE: Record<Status, { label: string; text: string; bg: string }> = {
  pass: { label: "Pass", text: "text-pass", bg: "bg-pass-bg" },
  fail: { label: "Fail", text: "text-fail", bg: "bg-fail-bg" },
  blocked: { label: "Blocked", text: "text-warn", bg: "bg-warn-bg" },
  error: { label: "Error", text: "text-fail", bg: "bg-fail-bg" },
  running: { label: "Running", text: "text-accent", bg: "bg-info-bg" },
  waiting: { label: "Waiting", text: "text-faint", bg: "bg-subtle" },
};

export function StatusIcon({ status, size = 16, className }: { status: Status; size?: number; className?: string }) {
  const props = { size, strokeWidth: 1.75, "aria-hidden": true, className: cx(STYLE[status].text, className) };
  switch (status) {
    case "pass":
      return <CircleCheck {...props} />;
    case "fail":
      return <CircleX {...props} />;
    case "blocked":
      return <CircleSlash {...props} />;
    case "error":
      return <CircleAlert {...props} />;
    case "running":
      return <Spinner size={size} className={STYLE.running.text} />;
    case "waiting":
      return <CircleDashed {...props} />;
  }
}

/** Status as icon + word + colour (never colour alone). */
export function StatusPill({ status, label, className }: { status: Status; label?: string; className?: string }) {
  const s = STYLE[status];
  return (
    <span
      className={cx(
        "inline-flex h-6 items-center gap-1.5 rounded-sm px-2 text-xs font-medium whitespace-nowrap",
        s.bg,
        s.text,
        className,
      )}
    >
      <StatusIcon status={status} size={14} />
      {label ?? s.label}
    </span>
  );
}

const SEVERITY: Record<Severity, string> = {
  high: "text-fail bg-fail-bg",
  medium: "text-warn bg-warn-bg",
  low: "text-muted bg-subtle",
};

export function SeverityBadge({ severity }: { severity: Severity }) {
  return (
    <span
      className={cx("inline-flex h-5 items-center rounded-sm px-1.5 text-2xs font-semibold uppercase tracking-wide", SEVERITY[severity])}
    >
      {severity}
    </span>
  );
}

export function Badge({ children, className }: { children: React.ReactNode; className?: string }) {
  return (
    <span
      className={cx(
        "inline-flex h-5 items-center rounded-sm border border-line bg-subtle px-1.5 text-2xs font-medium text-muted whitespace-nowrap",
        className,
      )}
    >
      {children}
    </span>
  );
}
