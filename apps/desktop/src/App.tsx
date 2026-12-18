import { lazy, Suspense, useReducer, useState } from "react";

import { initialWorkshop, workshopReducer } from "./lib/workshop";
import { AgentList } from "./screens/AgentList";
import { AgentProfile } from "./screens/AgentProfile";
import { Settings } from "./screens/Settings";
import { Wizard } from "./screens/Wizard";

// three.js is only needed by the workshop: load it in its own chunk on first visit.
const Workshop = lazy(() => import("./screens/Workshop").then((m) => ({ default: m.Workshop })));

type Page =
  | { name: "agents"; created?: string }
  | { name: "wizard" }
  | { name: "workshop" }
  | { name: "settings" }
  | { name: "profile"; id: string };

export function App() {
  const [page, setPage] = useState<Page>({ name: "agents" });
  // The workshop look lives here so it survives switching pages during the session.
  const [workshop, dispatchWorkshop] = useReducer(workshopReducer, initialWorkshop);
  const wide = page.name === "workshop";

  const nav = (
    target: Extract<Page, { name: "agents" | "settings" | "workshop" }>,
    label: string,
  ) => (
    <button
      type="button"
      onClick={() => setPage(target)}
      aria-current={
        page.name === target.name || (target.name === "agents" && page.name === "profile")
          ? "page"
          : undefined
      }
      className="px-1 py-1 underline-offset-8 aria-[current=page]:underline aria-[current=page]:decoration-accent aria-[current=page]:decoration-2"
    >
      {label}
    </button>
  );

  return (
    <div className="min-h-screen">
      <header className="border-b border-rule">
        <div
          className={`mx-auto flex ${wide ? "max-w-[80rem]" : "max-w-[42rem]"} items-baseline justify-between px-8 py-4`}
        >
          <p className="font-serif text-xl">A-WORLD</p>
          <nav aria-label="Main" className="flex gap-5">
            {nav({ name: "agents" }, "Agents")}
            {nav({ name: "workshop" }, "Workshop")}
            {nav({ name: "settings" }, "Settings")}
          </nav>
        </div>
      </header>
      <main>
        {page.name === "agents" && (
          <AgentList
            onCreate={() => setPage({ name: "wizard" })}
            onOpen={(id) => setPage({ name: "profile", id })}
            highlight={page.created}
          />
        )}
        {page.name === "wizard" && (
          <Wizard
            onCancel={() => setPage({ name: "agents" })}
            onCreated={(agent) => setPage({ name: "agents", created: agent.id })}
          />
        )}
        {page.name === "workshop" && (
          <Suspense fallback={<p className="px-8 py-10 text-muted">Opening the workshop…</p>}>
            <Workshop state={workshop} dispatch={dispatchWorkshop} />
          </Suspense>
        )}
        {page.name === "profile" && (
          <AgentProfile key={page.id} id={page.id} onBack={() => setPage({ name: "agents" })} />
        )}
        {page.name === "settings" && <Settings />}
      </main>
    </div>
  );
}
