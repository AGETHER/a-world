import { useEffect, useState } from "react";

import { commands, type AgentSummary } from "../api";
import { PrimaryButton } from "../components/Field";
import { stateLabel } from "../lib/agentState";
import { describe } from "../lib/result";

type Load =
  | { kind: "loading" }
  | { kind: "ready"; agents: AgentSummary[] }
  | { kind: "error"; message: string };

export function AgentList({
  onCreate,
  onOpen,
  highlight,
}: {
  onCreate: () => void;
  onOpen: (id: string) => void;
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
              <h2>
                <button
                  type="button"
                  onClick={() => onOpen(agent.id)}
                  className="block w-full text-left"
                  aria-labelledby={`agent-name-${agent.id}`}
                >
                  <span className="flex items-baseline justify-between gap-4">
                    <span
                      id={`agent-name-${agent.id}`}
                      className="text-xl underline decoration-rule underline-offset-4"
                    >
                      {agent.avatar && !agent.avatar.startsWith("#") && (
                        <span aria-hidden="true" className="mr-2">
                          {agent.avatar}
                        </span>
                      )}
                      {agent.name}
                    </span>
                    <span className="shrink-0 font-sans text-sm text-muted">
                      {stateLabel(agent.state)}
                    </span>
                  </span>
                  {agent.bio && (
                    <span className="mt-1 block font-sans text-base text-muted">{agent.bio}</span>
                  )}
                </button>
              </h2>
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
