import { useEffect, useState } from "react";

import { commands, type AgentSummary } from "../api";
import { PrimaryButton } from "../components/Field";
import { describe } from "../lib/result";

const STATE_LABELS: Record<string, string> = {
  born: "Born, not yet awake",
  awake: "Awake",
  paused: "Paused",
  asleep: "Asleep",
  retired: "Retired",
};

type Load =
  | { kind: "loading" }
  | { kind: "ready"; agents: AgentSummary[] }
  | { kind: "error"; message: string };

export function AgentList({
  onCreate,
  highlight,
}: {
  onCreate: () => void;
  highlight?: string | undefined;
}) {
  const [load, setLoad] = useState<Load>({ kind: "loading" });

  useEffect(() => {
    void commands
      .listAgents()
      .then((r) =>
        setLoad(
          r.status === "ok"
            ? { kind: "ready", agents: r.data }
            : { kind: "error", message: describe(r.error) },
        ),
      );
  }, []);

  return (
    <article className="mx-auto max-w-[42rem] px-8 py-10">
      <div className="flex items-baseline justify-between gap-4">
        <h1 className="text-3xl">Your agents</h1>
        {load.kind === "ready" && load.agents.length > 0 && (
          <PrimaryButton onClick={onCreate}>New agent</PrimaryButton>
        )}
      </div>

      {load.kind === "loading" && <p className="mt-8 text-muted">Loading your agents…</p>}
      {load.kind === "error" && (
        <p role="alert" className="mt-8 text-danger">
          Your agents could not be loaded. {load.message}
        </p>
      )}
      {load.kind === "ready" && load.agents.length === 0 && (
        <div className="mt-8 flex flex-col items-start gap-4">
          <p>
            You have no agents yet. An agent has its own name, personality and goals, and remembers
            what happens to it.
          </p>
          <PrimaryButton onClick={onCreate}>Create your first agent</PrimaryButton>
        </div>
      )}
      {load.kind === "ready" && load.agents.length > 0 && (
        <ul className="mt-8 divide-y divide-rule border-y border-rule">
          {load.agents.map((agent) => (
            <li
              key={agent.id}
              className="py-5"
              aria-current={agent.id === highlight ? "true" : undefined}
            >
              <div className="flex items-baseline justify-between gap-4">
                <h2 className="text-xl">
                  {agent.avatar && !agent.avatar.startsWith("#") && (
                    <span className="mr-2">{agent.avatar}</span>
                  )}
                  {agent.name}
                </h2>
                <span className="shrink-0 text-sm text-muted">
                  {STATE_LABELS[agent.state] ?? agent.state}
                </span>
              </div>
              {agent.bio && <p className="mt-1 text-muted">{agent.bio}</p>}
              {agent.id === highlight && (
                <p className="mt-2 text-sm text-accent">Created just now.</p>
              )}
            </li>
          ))}
        </ul>
      )}
    </article>
  );
}
