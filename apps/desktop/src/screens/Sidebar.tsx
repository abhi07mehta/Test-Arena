import { CircleAlert, FileText, Monitor, Moon, Plus, Sun, X } from "lucide-react";
import type { AppInfo } from "../types";
import type { RecentPlan } from "../lib/recent";
import type { ThemeChoice } from "../lib/theme";
import { ago } from "../lib/format";
import { Button, cx, IconButton, Kbd, StatusIcon, Tooltip } from "../ui";

export function Logo() {
  return (
    <svg width="20" height="20" viewBox="0 0 20 20" aria-hidden="true" className="shrink-0">
      <rect width="20" height="20" rx="5" className="fill-accent" />
      <path d="M5 6h10M10 6v9" stroke="var(--accent-fg)" strokeWidth="2" strokeLinecap="round" />
      <circle cx="14.5" cy="13.5" r="1.75" fill="var(--accent-fg)" />
    </svg>
  );
}

const THEMES: { value: ThemeChoice; label: string; icon: typeof Sun }[] = [
  { value: "system", label: "Use the system theme", icon: Monitor },
  { value: "light", label: "Light theme", icon: Sun },
  { value: "dark", label: "Dark theme", icon: Moon },
];

export function Sidebar({
  recent,
  current,
  busy,
  info,
  theme,
  onTheme,
  onOpen,
  onPick,
  onForget,
}: {
  recent: RecentPlan[];
  current: string | null;
  busy: boolean;
  info: AppInfo | null;
  theme: ThemeChoice;
  onTheme: (t: ThemeChoice) => void;
  onOpen: () => void;
  onPick: (path: string) => void;
  onForget: (path: string) => void;
}) {
  const setupProblem = info && (!info.node || !info.sidecar);
  return (
    <nav aria-label="Plans" className="flex w-60 shrink-0 flex-col border-r border-line bg-subtle">
      <div className="flex h-12 items-center gap-2 px-4">
        <Logo />
        <span className="text-sm font-semibold tracking-tight">Test-Arena</span>
      </div>

      <div className="flex items-center justify-between px-4 pt-3 pb-1">
        <h2 className="text-2xs font-medium tracking-wide text-faint uppercase">Plans</h2>
        <Tooltip content={<span className="flex items-center gap-1.5">Open a plan <Kbd>Ctrl O</Kbd></span>}>
          <IconButton label="Open a plan" size="sm" onClick={onOpen} disabled={busy}>
            <Plus size={16} />
          </IconButton>
        </Tooltip>
      </div>

      <ul className="min-h-0 flex-1 space-y-0.5 overflow-y-auto px-2 pb-2">
        {recent.length === 0 && <li className="px-2 py-1.5 text-xs text-faint">No plans opened yet.</li>}
        {recent.map((p) => {
          const active = p.path === current;
          return (
            <li key={p.path} className="group relative">
              <button
                type="button"
                onClick={() => onPick(p.path)}
                disabled={busy && !active}
                aria-current={active ? "page" : undefined}
                title={p.path}
                className={cx(
                  "flex w-full items-center gap-2 rounded-md py-1.5 pr-8 pl-2 text-left transition-colors disabled:opacity-50",
                  active ? "bg-surface text-fg shadow-[inset_0_0_0_1px_var(--border)]" : "text-muted hover:bg-hover hover:text-fg",
                )}
              >
                {p.last ? (
                  <StatusIcon status={p.last.passed ? "pass" : "fail"} size={14} />
                ) : (
                  <FileText size={14} aria-hidden="true" className="text-faint" />
                )}
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm font-medium">{p.name}</span>
                  {p.last && <span className="block truncate text-2xs text-faint">Last run {ago(p.last.at)}</span>}
                </span>
              </button>
              {!active && (
                <IconButton
                  label={`Remove ${p.name} from the list`}
                  size="sm"
                  className="absolute top-1/2 right-1 hidden -translate-y-1/2 group-focus-within:inline-flex group-hover:inline-flex"
                  onClick={() => onForget(p.path)}
                >
                  <X size={14} />
                </IconButton>
              )}
            </li>
          );
        })}
      </ul>

      {setupProblem && (
        <div className="mx-3 mb-2 flex gap-2 rounded-md border border-warn/30 bg-warn-bg p-2 text-xs text-warn" role="status">
          <CircleAlert size={14} className="mt-0.5 shrink-0" aria-hidden="true" />
          <span>{!info.node ? "Node.js 20+ is not installed." : "The browser driver was not found."} Runs will fail until it is.</span>
        </div>
      )}

      <div className="flex items-center gap-1 border-t border-line px-3 py-2">
        <div role="radiogroup" aria-label="Theme" className="flex rounded-md border border-line bg-surface p-0.5">
          {THEMES.map(({ value, label, icon: Icon }) => (
            <button
              key={value}
              type="button"
              role="radio"
              aria-checked={theme === value}
              aria-label={label}
              title={label}
              onClick={() => onTheme(value)}
              className={cx(
                "inline-flex size-6 items-center justify-center rounded-sm transition-colors",
                theme === value ? "bg-hover text-fg" : "text-faint hover:text-fg",
              )}
            >
              <Icon size={14} aria-hidden="true" />
            </button>
          ))}
        </div>
        <span className="ml-auto text-2xs text-faint">{info ? `v${info.version}` : ""}</span>
      </div>
    </nav>
  );
}

export function OpenPlanButton({ onClick, disabled }: { onClick: () => void; disabled?: boolean }) {
  return (
    <Button variant="primary" onClick={onClick} disabled={disabled} icon={<FileText size={16} />}>
      Open plan…
    </Button>
  );
}
