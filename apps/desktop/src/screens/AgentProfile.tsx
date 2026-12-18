import { useEffect, useRef, useState } from "react";

import { commands } from "../api";
import type { AgentDetail } from "../bindings";
import { QuietButton } from "../components/Field";
import { describe } from "../lib/result";
import { MemoryBrowser } from "./profile/MemoryBrowser";
import { ProfileDetails } from "./profile/ProfileDetails";
import { AgentStatus, SoulExport } from "./profile/StatusAndExport";
import { request } from "./profile/shared";
import { TraceInspector } from "./profile/TraceInspector";

const sections = ["Profile", "Status", "Memories", "Traces", "Export soul"] as const;

export function AgentProfile({ id, onBack }: { id: string; onBack: () => void }) {
  const [section, setSection] = useState<(typeof sections)[number]>("Profile");
  const [agent, setAgent] = useState<AgentDetail | null>(null);
  const [loadError, setLoadError] = useState("");
  const [revision, setRevision] = useState(0);
  const [conflict, setConflict] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);

  useEffect(() => {
    let active = true;
    void request(commands.getAgent(id)).then((result) => {
      if (!active) return;
      if (result.status === "ok") setAgent(result.data);
      else setLoadError(describe(result.error));
    });
    return () => {
      active = false;
    };
  }, [id, revision]);

  useEffect(() => {
    heading.current?.focus();
  }, []);

  function reload() {
    setAgent(null);
    setLoadError("");
    setRevision((value) => value + 1);
  }

  return (
    <article className="mx-auto max-w-[42rem] px-8 py-10">
      <QuietButton onClick={onBack}>Back to agents</QuietButton>
      <h1 ref={heading} tabIndex={-1} className="mt-4 wrap-anywhere text-3xl">
        {agent?.summary.name ?? "Agent profile"}
      </h1>
      {conflict && (
        <p role="alert" className="mt-4 text-danger">
          This profile changed elsewhere. Your edits were not saved. Review the latest profile
          before editing again.
        </p>
      )}
      {loadError ? (
        <div className="mt-4">
          <p role="alert" className="text-danger">
            The agent profile could not be loaded. {loadError}
          </p>
          <QuietButton onClick={reload}>Try again</QuietButton>
        </div>
      ) : !agent ? (
        <p role="status" className="mt-4 text-muted">
          Loading profile…
        </p>
      ) : (
        <>
          <nav
            aria-label="Agent profile sections"
            className="mt-6 flex flex-wrap gap-x-5 gap-y-2 border-b border-rule"
          >
            {sections.map((name) => (
              <button
                key={name}
                type="button"
                aria-current={section === name ? "page" : undefined}
                onClick={() => setSection(name)}
                className="py-2 underline-offset-8 aria-[current=page]:underline aria-[current=page]:decoration-accent aria-[current=page]:decoration-2"
              >
                {name}
              </button>
            ))}
          </nav>
          <section className="mt-6" aria-label="Profile" hidden={section !== "Profile"}>
            <ProfileDetails
              agent={agent}
              onEdit={() => setConflict(false)}
              onSaved={setAgent}
              onConflict={() => {
                setConflict(true);
                reload();
              }}
            />
          </section>
          {section !== "Profile" && (
            <section className="mt-6" aria-label={section}>
              {section === "Status" && <AgentStatus id={id} agent={agent} />}
              {section === "Memories" && <MemoryBrowser id={id} />}
              {section === "Traces" && <TraceInspector id={id} />}
              {section === "Export soul" && <SoulExport id={id} />}
            </section>
          )}
        </>
      )}
    </article>
  );
}
