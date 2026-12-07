import { useId, type ReactNode } from "react";

import { chars } from "../lib/limits";

interface FieldProps {
  label: string;
  help?: string | undefined;
  error?: string | undefined;
  /** Shows "n / max" under the input. */
  count?: { value: string; max: number } | undefined;
  children: (props: { id: string; describedBy: string | undefined; invalid: boolean }) => ReactNode;
}

/** Label, input, help and error, wired for screen readers. */
export function Field({ label, help, error, count, children }: FieldProps) {
  const id = useId();
  const helpId = `${id}-help`;
  const errorId = `${id}-error`;
  const describedBy =
    [help ? helpId : null, error ? errorId : null].filter(Boolean).join(" ") || undefined;
  return (
    <div className="flex flex-col gap-1.5">
      <label htmlFor={id} className="font-medium">
        {label}
      </label>
      {children({ id, describedBy, invalid: Boolean(error) })}
      <div className="flex justify-between gap-4 text-sm">
        <div>
          {help && (
            <p id={helpId} className="text-muted">
              {help}
            </p>
          )}
          {error && (
            <p id={errorId} className="text-danger" role="alert">
              {error}
            </p>
          )}
        </div>
        {count && (
          <p className="shrink-0 text-muted tabular-nums" aria-hidden="true">
            {chars(count.value)} / {count.max}
          </p>
        )}
      </div>
    </div>
  );
}

export const inputClass =
  "w-full rounded-sm border border-rule bg-field px-3 py-2 text-ink placeholder:text-muted/70 aria-[invalid=true]:border-danger";

export function PrimaryButton(props: React.ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button
      type="button"
      {...props}
      className="rounded-sm bg-accent px-4 py-2 font-medium text-accent-ink disabled:opacity-50"
    />
  );
}

export function QuietButton(props: React.ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button
      type="button"
      {...props}
      className="rounded-sm px-3 py-2 text-ink underline decoration-rule decoration-1 underline-offset-4 hover:decoration-ink disabled:opacity-50"
    />
  );
}
