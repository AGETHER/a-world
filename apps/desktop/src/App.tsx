import { useState } from "react";

import { AgentList } from "./screens/AgentList";
import { Settings } from "./screens/Settings";
import { Wizard } from "./screens/Wizard";

type Page = { name: "agents"; created?: string } | { name: "wizard" } | { name: "settings" };

export function App() {
  const [page, setPage] = useState<Page>({ name: "agents" });

  const nav = (target: Page["name"], label: string) => (
    <button
      type="button"
      onClick={() => setPage({ name: target } as Page)}
      aria-current={page.name === target ? "page" : undefined}
      className="px-1 py-1 underline-offset-8 aria-[current=page]:underline aria-[current=page]:decoration-accent aria-[current=page]:decoration-2"
    >
      {label}
    </button>
  );

  return (
    <div className="min-h-screen">
      <header className="border-b border-rule">
        <div className="mx-auto flex max-w-[42rem] items-baseline justify-between px-8 py-4">
          <p className="font-serif text-xl">A-WORLD</p>
          <nav aria-label="Main" className="flex gap-5">
            {nav("agents", "Agents")}
            {nav("settings", "Settings")}
          </nav>
        </div>
      </header>
      <main>
        {page.name === "agents" && (
          <AgentList onCreate={() => setPage({ name: "wizard" })} highlight={page.created} />
        )}
        {page.name === "wizard" && (
          <Wizard
            onCancel={() => setPage({ name: "agents" })}
            onCreated={(agent) => setPage({ name: "agents", created: agent.id })}
          />
        )}
        {page.name === "settings" && <Settings />}
      </main>
    </div>
  );
}
