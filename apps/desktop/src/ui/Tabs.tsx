import * as RTabs from "@radix-ui/react-tabs";
import type { ReactNode } from "react";

export const Tabs = RTabs.Root;
export const TabPanel = RTabs.Content;

export function TabList({ children, label }: { children: ReactNode; label: string }) {
  return (
    <RTabs.List aria-label={label} className="flex h-10 items-end gap-4 border-b border-line px-6">
      {children}
    </RTabs.List>
  );
}

export function Tab({ value, children, count }: { value: string; children: ReactNode; count?: number }) {
  return (
    <RTabs.Trigger
      value={value}
      className="-mb-px inline-flex h-10 items-center gap-1.5 border-b-2 border-transparent px-0.5 text-sm font-medium text-muted transition-colors hover:text-fg data-[state=active]:border-accent data-[state=active]:text-fg"
    >
      {children}
      {count !== undefined && (
        <span className="rounded-sm bg-subtle px-1.5 text-2xs leading-4 font-semibold text-faint">{count}</span>
      )}
    </RTabs.Trigger>
  );
}
