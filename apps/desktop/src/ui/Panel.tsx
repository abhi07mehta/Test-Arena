import type { ReactNode } from "react";
import { cx } from "./cx";

export function Panel({ className, children, ...rest }: React.HTMLAttributes<HTMLElement>) {
  return (
    <section className={cx("rounded-lg border border-line bg-surface", className)} {...rest}>
      {children}
    </section>
  );
}

export function PanelHeader({
  title,
  id,
  description,
  actions,
}: {
  title: ReactNode;
  id?: string;
  description?: ReactNode;
  actions?: ReactNode;
}) {
  return (
    <header className="flex min-h-11 items-center gap-3 border-b border-line px-4 py-2">
      <div className="min-w-0 flex-1">
        <h2 id={id} className="text-sm font-semibold text-fg">
          {title}
        </h2>
        {description && <p className="text-xs text-faint">{description}</p>}
      </div>
      {actions}
    </header>
  );
}

export function Stat({ label, value, hint }: { label: string; value: ReactNode; hint?: ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="text-2xs font-medium tracking-wide text-faint uppercase">{label}</dt>
      <dd className="mt-0.5 truncate text-base font-semibold text-fg">{value}</dd>
      {hint && <dd className="truncate text-xs text-faint">{hint}</dd>}
    </div>
  );
}

export function Kbd({ children }: { children: ReactNode }) {
  return (
    <kbd className="inline-flex h-5 min-w-5 items-center justify-center rounded-sm border border-line bg-subtle px-1 text-2xs text-faint">
      {children}
    </kbd>
  );
}

export function EmptyState({
  icon,
  title,
  children,
  actions,
}: {
  icon?: ReactNode;
  title: string;
  children?: ReactNode;
  actions?: ReactNode;
}) {
  return (
    <div className="flex flex-col items-start gap-3 px-6 py-10">
      {icon && <div className="flex size-10 items-center justify-center rounded-lg border border-line bg-subtle text-muted">{icon}</div>}
      <div>
        <h3 className="text-base font-semibold">{title}</h3>
        {children && <div className="mt-1 max-w-prose text-sm text-muted">{children}</div>}
      </div>
      {actions && <div className="flex gap-2">{actions}</div>}
    </div>
  );
}

export function Banner({
  tone,
  title,
  children,
  actions,
}: {
  tone: "error" | "warn" | "info";
  title: string;
  children?: ReactNode;
  actions?: ReactNode;
}) {
  const style = {
    error: "border-fail/30 bg-fail-bg text-fail",
    warn: "border-warn/30 bg-warn-bg text-warn",
    info: "border-info/30 bg-info-bg text-info",
  }[tone];
  return (
    <div role={tone === "error" ? "alert" : "status"} className={cx("flex items-start gap-3 rounded-lg border px-3 py-2.5", style)}>
      <div className="min-w-0 flex-1">
        <p className="text-sm font-semibold">{title}</p>
        {children && <div className="mt-0.5 text-sm break-words whitespace-pre-wrap text-fg/80">{children}</div>}
      </div>
      {actions}
    </div>
  );
}

export function Skeleton({ className }: { className?: string }) {
  return <div aria-hidden="true" className={cx("animate-pulse rounded-md bg-hover", className)} />;
}
