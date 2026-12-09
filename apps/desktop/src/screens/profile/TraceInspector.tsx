import { useEffect, useRef, useState } from "react";

import { commands } from "../../api";
import type { TraceDetail, TraceView } from "../../bindings";
import { QuietButton } from "../../components/Field";
import { describe, type CommandResult } from "../../lib/result";
import { Metadata, request, Timestamp } from "./shared";

export function TraceInspector({ id }: { id: string }) {
  const [list, setList] = useState<CommandResult<TraceView[]> | null>(null);
  const [stepId, setStepId] = useState<number | null>(null);
  const lastOpened = useRef<HTMLAnchorElement>(null);

  useEffect(() => {
    let active = true;
    void request(commands.listTraces(id, 500)).then((result) => {
      if (active) setList(result);
    });
    return () => {
      active = false;
    };
  }, [id]);

  useEffect(() => {
    if (stepId === null) lastOpened.current?.focus();
  }, [stepId]);

  return (
    <>
      <div hidden={stepId !== null}>
        <h2 className="text-xl">Recent steps</h2>
        {!list && (
          <p role="status" className="mt-4 text-muted">
            Loading steps…
          </p>
        )}
        {list?.status === "error" && (
          <p role="alert" className="mt-4 text-danger">
            {describe(list.error)}
          </p>
        )}
        {list?.status === "ok" &&
          (list.data.length === 0 ? (
            <p className="mt-4 text-muted">No steps recorded.</p>
          ) : (
            <ul className="mt-4 divide-y divide-rule border-y border-rule">
              {list.data.map((trace) => (
                <li key={trace.step_id}>
                  <a
                    href={`#trace-${trace.step_id}`}
                    className="block space-y-1 py-4"
                    onClick={(event) => {
                      event.preventDefault();
                      lastOpened.current = event.currentTarget;
                      setStepId(trace.step_id);
                    }}
                  >
                    <span className="font-medium underline decoration-rule underline-offset-4">
                      Step {trace.step_id}
                    </span>
                    <span className="block text-sm text-muted">
                      Tick {trace.tick} · <Timestamp value={trace.created_at} />
                    </span>
                    <span className="block wrap-anywhere">{trace.action}</span>
                  </a>
                </li>
              ))}
            </ul>
          ))}
      </div>
      {stepId !== null && (
        <FullTrace key={stepId} id={id} stepId={stepId} onBack={() => setStepId(null)} />
      )}
    </>
  );
}

function FullTrace({ id, stepId, onBack }: { id: string; stepId: number; onBack: () => void }) {
  const [trace, setTrace] = useState<CommandResult<TraceDetail> | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);

  useEffect(() => {
    let active = true;
    heading.current?.focus();
    void request(commands.getTrace(id, stepId)).then((result) => {
      if (active) setTrace(result);
    });
    return () => {
      active = false;
    };
  }, [id, stepId]);

  return (
    <section className="space-y-5" aria-labelledby={`trace-${stepId}`}>
      <QuietButton onClick={onBack}>Back to steps</QuietButton>
      <h2 ref={heading} id={`trace-${stepId}`} tabIndex={-1} className="text-2xl">
        Step {stepId}
      </h2>
      {!trace && (
        <p role="status" className="text-muted">
          Loading trace…
        </p>
      )}
      {trace?.status === "error" && (
        <p role="alert" className="text-danger">
          {describe(trace.error)}
        </p>
      )}
      {trace?.status === "ok" && (
        <>
          <Metadata
            items={[
              ["Tick", trace.data.view.tick],
              ["Recorded", <Timestamp value={trace.data.view.created_at} />],
              ["Provider", trace.data.view.provider || "None"],
              ["Input tokens", trace.data.view.input_tokens],
              ["Output tokens", trace.data.view.output_tokens],
              ["Latency", `${trace.data.view.latency_ms} ms`],
              [
                "Prompt hash",
                trace.data.prompt_hash ? <code>{trace.data.prompt_hash}</code> : "None",
              ],
            ]}
          />
          <TraceText label="Action" value={trace.data.view.action} />
          <TraceText label="Result" value={trace.data.view.result} />
          <TraceText label="Perception" value={trace.data.perception} />
          <h3 className="text-xl">Recalled memories</h3>
          {trace.data.recalled.length ? (
            <ul className="list-disc space-y-2 pl-5">
              {trace.data.recalled.map((memory) => (
                <li key={memory.id} className="whitespace-pre-wrap wrap-anywhere">
                  {memory.content === null ? (
                    `Deleted memory (${memory.id})`
                  ) : (
                    <>
                      {memory.kind && (
                        <span className="block text-sm text-muted">{memory.kind}</span>
                      )}
                      {memory.content}
                    </>
                  )}
                </li>
              ))}
            </ul>
          ) : (
            <p className="text-muted">No memories recalled.</p>
          )}
          <TraceText
            label="Prompt"
            value={trace.data.prompt ?? (trace.data.prompt_hash ? "Pruned" : "No prompt recorded.")}
          />
          <TraceText label="Raw output" value={trace.data.raw_output ?? "No output recorded."} />
        </>
      )}
    </section>
  );
}

function TraceText({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <h3 className="mb-2 text-xl">{label}</h3>
      <pre className="rounded-sm border border-rule bg-field p-3 text-sm whitespace-pre-wrap wrap-anywhere">
        {value}
      </pre>
    </div>
  );
}
