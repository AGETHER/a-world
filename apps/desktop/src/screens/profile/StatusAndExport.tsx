import { useEffect, useState } from "react";

import { commands } from "../../api";
import type { AgentDetail, UsageView } from "../../bindings";
import { Field, inputClass, PrimaryButton, QuietButton } from "../../components/Field";
import { stateLabel } from "../../lib/agentState";
import { describe, type CommandResult } from "../../lib/result";
import { Metadata, request, Timestamp } from "./shared";

export function AgentStatus({ id, agent }: { id: string; agent: AgentDetail }) {
  const [usage, setUsage] = useState<CommandResult<UsageView> | null>(null);

  useEffect(() => {
    let active = true;
    void request(commands.usageSummary(id)).then((result) => {
      if (active) setUsage(result);
    });
    return () => {
      active = false;
    };
  }, [id]);

  return (
    <div className="space-y-5">
      <h2 className="text-xl">Lifecycle</h2>
      <Metadata
        items={[
          ["State", stateLabel(agent.summary.state)],
          ["Reason", agent.state_reason || "Unknown"],
          ["Since", agent.state_since ? <Timestamp value={agent.state_since} /> : "Unknown"],
          ["Location", agent.location || "Unknown"],
        ]}
      />
      <h2 className="text-xl">Simulated drive levels</h2>
      <Metadata
        items={[
          ["Social drive", `${agent.drives.social} / 100`],
          ["Curiosity drive", `${agent.drives.curiosity} / 100`],
          ["Rest drive", `${agent.drives.rest} / 100`],
        ]}
      />
      <h2 className="text-xl">Usage summary</h2>
      {!usage && (
        <p role="status" className="text-muted">
          Loading usage…
        </p>
      )}
      {usage?.status === "error" && (
        <p role="alert" className="text-danger">
          {describe(usage.error)}
        </p>
      )}
      {usage?.status === "ok" && (
        <Metadata
          items={[
            ["Chat calls this hour", usage.data.calls_this_hour],
            ["Chat calls remaining", usage.data.calls_remaining_this_hour],
            ["Window resets", <Timestamp value={usage.data.window_resets_at} />],
          ]}
        />
      )}
    </div>
  );
}

export function SoulExport({ id }: { id: string }) {
  const [json, setJson] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [copied, setCopied] = useState(false);

  async function exportSoul() {
    setBusy(true);
    setJson(null);
    setError("");
    setCopied(false);
    const result = await request(commands.exportSoul(id));
    setBusy(false);
    if (result.status === "ok") setJson(result.data);
    else setError(describe(result.error));
  }

  async function copy() {
    if (json === null) return;
    setError("");
    setCopied(false);
    try {
      await navigator.clipboard.writeText(json);
      setCopied(true);
    } catch {
      setError("Could not copy to the clipboard. You can select and copy the JSON below.");
    }
  }

  return (
    <div className="space-y-4">
      <div className="flex gap-3">
        <PrimaryButton disabled={busy} onClick={() => void exportSoul()}>
          {busy ? "Exporting…" : "Export soul"}
        </PrimaryButton>
        {json !== null && <QuietButton onClick={() => void copy()}>Copy</QuietButton>}
      </div>
      {error && (
        <p role="alert" className="text-danger">
          {error}
        </p>
      )}
      {copied && <p role="status">Soul JSON copied.</p>}
      {json !== null && (
        <Field label="Soul JSON">
          {({ id }) => (
            <textarea
              id={id}
              className={`${inputClass} font-mono text-sm`}
              rows={12}
              value={json}
              readOnly
              spellCheck={false}
            />
          )}
        </Field>
      )}
    </div>
  );
}
