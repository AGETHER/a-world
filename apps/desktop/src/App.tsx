import { lazy, Suspense, useEffect, useReducer, useRef, useState } from "react";

import { loadLook, saveLook } from "./lib/lookStore";
import { sameLook, workshopReducer, type Look, type WorkshopState } from "./lib/workshop";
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
  | { name: "profile"; id: string }
  | { name: "settings" };

export function App() {
  const [page, setPage] = useState<Page>({ name: "agents" });
  // The workshop look lives here so it survives switching pages, and it is saved on this
  // device so it survives app restarts. Undo history is kept for the session only.
  const [stored] = useState(loadLook);
  const [workshop, dispatchWorkshop] = useReducer(
    workshopReducer,
    stored.look,
    (look: Look): WorkshopState => ({ look, past: [] }),
  );
  const [saved, setSaved] = useState(true);
  // The look the user took to the wizard. It is kept so the workshop can still say that this
  // look is the one that was saved.
  const [keptLook, setKeptLook] = useState<Look | null>(null);
  const lastSaved = useRef(stored.look);
  useEffect(() => {
    if (workshop.look === lastSaved.current) return;
    lastSaved.current = workshop.look;
    // A record that could not be backed up is never overwritten (see `loadLook`).
    setSaved(stored.writable && saveLook(workshop.look, stored.extra));
  }, [workshop.look, stored.extra, stored.writable]);
  const nav = (target: Exclude<Page, { name: "profile" }>, label: string) => (
    <button
      type="button"
      onClick={() => setPage(target)}
      aria-current={
        page.name === target.name || (target.name === "agents" && page.name === "profile")
          ? "page"
          : undefined
      }
      className="rounded-full px-3 py-1 font-semibold text-ink aria-[current=page]:bg-accent-soft"
    >
      {label}
    </button>
  );

  return (
    <div className="min-h-screen">
      <header className="border-b border-rule">
        <div className="mx-auto flex max-w-[80rem] items-baseline justify-between px-8 py-4">
          <p className="font-display text-xl font-extrabold">A-WORLD</p>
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
            workshop={workshop}
            dispatchWorkshop={dispatchWorkshop}
          />
        )}
        {page.name === "workshop" && (
          <Suspense fallback={<p className="px-8 py-10 text-muted">Opening the workshop…</p>}>
            <Workshop
              state={workshop}
              dispatch={dispatchWorkshop}
              saved={saved}
              kept={keptLook !== null && sameLook(keptLook, workshop.look)}
              onCreateAgent={() => {
                setKeptLook(workshop.look);
                setPage({ name: "wizard" });
              }}
            />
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
