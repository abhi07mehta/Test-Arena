import { Check, CircleAlert, Info, Loader } from "lucide-react";
import type { ReactNode } from "react";
import type { AppInfo } from "../types";
import { Kbd, Panel } from "../ui";
import { OpenPlanButton } from "./Sidebar";

function CheckRow({
  ok,
  pending,
  info,
  title,
  children,
}: {
  ok: boolean;
  pending?: boolean;
  info?: boolean;
  title: string;
  children: ReactNode;
}) {
  if (info) {
    return (
      <li className="flex gap-3 px-4 py-3">
        <Info size={16} aria-hidden="true" className="mt-0.5 text-faint" />
        <div className="min-w-0">
          <p className="text-sm font-medium">{title}</p>
          <div className="text-xs text-muted">{children}</div>
        </div>
      </li>
    );
  }
  return (
    <li className="flex gap-3 px-4 py-3">
      <span
        className={
          pending
            ? "mt-0.5 text-faint"
            : ok
              ? "mt-0.5 text-pass"
              : "mt-0.5 text-warn"
        }
      >
        {pending ? (
          <Loader size={16} aria-hidden="true" className="animate-spin" />
        ) : ok ? (
          <Check size={16} aria-hidden="true" />
        ) : (
          <CircleAlert size={16} aria-hidden="true" />
        )}
      </span>
      <div className="min-w-0">
        <p className="text-sm font-medium">
          {title}
          <span className="sr-only">{pending ? ": checking" : ok ? ": ready" : ": needs attention"}</span>
        </p>
        <div className="text-xs text-muted">{children}</div>
      </div>
    </li>
  );
}

export function Welcome({ info, inApp, onOpen }: { info: AppInfo | null; inApp: boolean; onOpen: () => void }) {
  return (
    <div className="mx-auto w-full max-w-3xl px-8 py-12">
      <h1 className="text-xl font-semibold tracking-tight">Test your web app in every browser</h1>
      <p className="mt-2 max-w-prose text-sm text-muted">
        A plan lists what to check, in plain language. Test-Arena's agent works through it in Chromium, Firefox and
        WebKit, and reports what broke with screenshots as evidence.
      </p>
      <div className="mt-5 flex items-center gap-3">
        <OpenPlanButton onClick={onOpen} disabled={!inApp} />
        <span className="flex items-center gap-1.5 text-xs text-faint">
          or press <Kbd>Ctrl O</Kbd>
        </span>
      </div>

      <Panel className="mt-10" aria-labelledby="setup">
        <h2 id="setup" className="border-b border-line px-4 py-2.5 text-sm font-semibold">
          Setup
        </h2>
        <ul className="divide-y divide-line">
          <CheckRow ok={!!info?.node} pending={inApp && !info} title="Node.js 20 or newer">
            {info?.node ? (
              <>Found {info.node}.</>
            ) : (
              <>
                Install it from <code>nodejs.org</code>; the browser driver runs on it.
              </>
            )}
          </CheckRow>
          <CheckRow ok={!!info?.sidecar} pending={inApp && !info} title="Browser driver">
            {info?.sidecar ? (
              <span className="break-all">Found at {info.sidecar}.</span>
            ) : (
              <>
                Build it with <code>cd driver &amp;&amp; npm ci &amp;&amp; npm run build</code>, or set{" "}
                <code>TESTARENA_DRIVER</code>.
              </>
            )}
          </CheckRow>
          <CheckRow ok info title="Next: a plan">
            Write one with <code>test-arena init my-plan.yaml</code>, or start from <code>examples/plans/</code>. Browsers
            install with <code>npx playwright install</code>.
          </CheckRow>
        </ul>
      </Panel>
    </div>
  );
}
