import { useEffect, useState } from "react";

import { commands } from "../../api";
import type { MemoryView } from "../../bindings";
import { Field, inputClass, PrimaryButton, QuietButton } from "../../components/Field";
import { describe, type CommandResult } from "../../lib/result";
import { request, Timestamp } from "./shared";

const kinds = [
  ["episode", "Episode"],
  ["reflection", "Reflection"],
  ["relationship", "Relationship"],
  ["fact", "Fact"],
] as const;

export function MemoryBrowser({ id }: { id: string }) {
  const [queryInput, setQueryInput] = useState("");
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState("");
  const [result, setResult] = useState<CommandResult<MemoryView[]> | null>(null);
  const [confirmId, setConfirmId] = useState<string | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [deleteError, setDeleteError] = useState("");
  const [deleted, setDeleted] = useState(false);

  useEffect(() => {
    let active = true;
    const command = query
      ? commands.searchMemories(id, query, kind || null)
      : commands.listMemories(id, kind || null);
    void request(command).then((next) => {
      if (active) setResult(next);
    });
    return () => {
      active = false;
    };
  }, [id, kind, query]);

  function clearResults() {
    setResult(null);
    setConfirmId(null);
    setDeleteError("");
    setDeleted(false);
  }

  async function remove(memoryId: string) {
    setDeleting(true);
    setDeleteError("");
    setDeleted(false);
    const outcome = await request(commands.deleteMemory(memoryId));
    setDeleting(false);
    if (outcome.status === "error") {
      setDeleteError(describe(outcome.error));
      return;
    }
    setResult((previous) =>
      previous?.status === "ok"
        ? { status: "ok", data: previous.data.filter((memory) => memory.id !== memoryId) }
        : previous,
    );
    setConfirmId(null);
    setDeleted(true);
  }

  return (
    <>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          const next = queryInput.trim();
          if (next === query) return;
          clearResults();
          setQuery(next);
        }}
      >
        <fieldset disabled={deleting} className="flex flex-wrap items-start gap-x-4 gap-y-2">
          <legend className="sr-only">Find memories</legend>
          <div className="min-w-40 flex-1">
            <Field label="Search memories">
              {({ id }) => (
                <input
                  type="search"
                  className={inputClass}
                  id={id}
                  value={queryInput}
                  onChange={(event) => setQueryInput(event.target.value)}
                />
              )}
            </Field>
          </div>
          <Field label="Memory kind">
            {({ id }) => (
              <select
                id={id}
                className={inputClass}
                value={kind}
                onChange={(event) => {
                  clearResults();
                  setKind(event.target.value);
                }}
              >
                <option value="">All kinds</option>
                {kinds.map(([value, label]) => (
                  <option key={value} value={value}>
                    {label}
                  </option>
                ))}
              </select>
            )}
          </Field>
          <div className="mt-8">
            <PrimaryButton type="submit">Search</PrimaryButton>
          </div>
        </fieldset>
      </form>

      {!result && (
        <p role="status" className="mt-4 text-muted">
          Loading memories…
        </p>
      )}
      {result?.status === "error" && (
        <p role="alert" className="mt-4 text-danger">
          {describe(result.error)}
        </p>
      )}
      {deleted && (
        <p role="status" className="mt-4">
          Memory deleted.
        </p>
      )}
      {result?.status === "ok" &&
        (result.data.length === 0 ? (
          <p className="mt-4 text-muted">No memories found.</p>
        ) : (
          <ul className="mt-4 divide-y divide-rule border-y border-rule">
            {result.data.map((memory) => (
              <li key={memory.id} className="space-y-2 py-4">
                <p className="text-sm text-muted">
                  {kinds.find(([value]) => value === memory.kind)?.[1] ?? memory.kind}
                  {" · Importance "}
                  {memory.importance}
                  {" / 10 · "}
                  <Timestamp value={memory.created_at} />
                </p>
                <p className="whitespace-pre-wrap wrap-anywhere">{memory.content}</p>
                {confirmId === memory.id ? (
                  <div className="space-y-2" role="group" aria-label="Confirm memory deletion">
                    <p>This will permanently delete this memory.</p>
                    {deleteError && (
                      <p role="alert" className="text-danger">
                        {deleteError}
                      </p>
                    )}
                    <PrimaryButton disabled={deleting} onClick={() => void remove(memory.id)}>
                      {deleting ? "Deleting…" : "Confirm delete"}
                    </PrimaryButton>
                    <QuietButton disabled={deleting} onClick={() => setConfirmId(null)}>
                      Cancel
                    </QuietButton>
                  </div>
                ) : (
                  <QuietButton
                    disabled={deleting}
                    onClick={() => {
                      setDeleteError("");
                      setConfirmId(memory.id);
                    }}
                  >
                    Delete memory
                  </QuietButton>
                )}
              </li>
            ))}
          </ul>
        ))}
    </>
  );
}
