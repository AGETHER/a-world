import type { ReactNode } from "react";

import type { CommandResult } from "../../lib/result";

export function Metadata({ items }: { items: [string, ReactNode][] }) {
  return (
    <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-5 gap-y-2">
      {items.map(([label, value]) => (
        <div key={label} className="contents">
          <dt className="text-sm text-muted">{label}</dt>
          <dd className="whitespace-pre-wrap wrap-anywhere">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

export function Timestamp({ value }: { value: string }) {
  const date = new Date(value);
  const text = Number.isNaN(date.getTime())
    ? value
    : date.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
  return <time dateTime={value}>{text}</time>;
}

// Tauri can reject with an Error instead of returning a domain error.
export function request<T>(result: Promise<CommandResult<T>>): Promise<CommandResult<T>> {
  return result.catch(() => ({
    status: "error",
    error: { code: "unavailable", message: "the desktop command did not respond", field: null },
  }));
}
