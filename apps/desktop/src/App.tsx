import { useEffect, useState } from "react";

import { commands, type AppInfo } from "./api";

type State = { kind: "loading" } | { kind: "ready"; info: AppInfo } | { kind: "error" };

export function App() {
  const [state, setState] = useState<State>({ kind: "loading" });

  useEffect(() => {
    commands
      .appInfo()
      .then((info) => setState({ kind: "ready", info }))
      .catch(() => setState({ kind: "error" }));
  }, []);

  return (
    <main className="min-h-screen bg-stone-50 px-10 py-12 text-stone-900">
      <h1 className="text-2xl font-semibold tracking-tight">A-WORLD</h1>
      <p className="mt-2 text-sm text-stone-600" data-testid="status">
        {state.kind === "loading" && "Starting…"}
        {state.kind === "ready" && `${state.info.name} ${state.info.version}`}
        {state.kind === "error" && "The desktop backend is not available."}
      </p>
    </main>
  );
}
