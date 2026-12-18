interface Runtime {
  state: string;
  running: boolean;
  mode: "sandbox" | "shared";
  error: string | null;
}

export function connectRuntime(root: HTMLElement): (endpoint: string | null) => void {
  const state = root.querySelector<HTMLElement>("#runtime-state");
  const error = root.querySelector<HTMLElement>("#runtime-error");
  const buttons = Array.from(root.querySelectorAll<HTMLButtonElement>("button[data-command]"));
  const mode = root.querySelector<HTMLElement>("#runtime-mode");
  if (!state || !error || !mode) throw new Error("Missing runtime state controls.");

  let active: string | null = null;
  let timer: number | undefined;
  let cancel: AbortController | undefined;
  let pending = false;

  function allowed(runtime: Runtime, command: string | undefined): boolean {
    if (command === "start") return ["born", "asleep"].includes(runtime.state);
    if (command === "pause") return runtime.state === "awake" && runtime.running;
    if (command === "resume") return runtime.state === "paused" && runtime.running;
    return ["awake", "paused"].includes(runtime.state);
  }

  const request = async (command?: string) => {
    const url = active;
    if (!url || (pending && !command)) return;
    if (pending) cancel?.abort();
    pending = true;
    const controller = new AbortController();
    cancel = controller;
    if (command) for (const button of buttons) button.disabled = true;
    try {
      const result = await fetch(url, {
        signal: controller.signal,
        cache: "no-store",
        ...(command && {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(command),
        }),
      });
      if (cancel !== controller) return;
      if (result.status === 412) {
        error.textContent = "Configure the local chat and embedding models before starting the agent.";
        return;
      }
      if (!result.ok) {
        error.textContent = "The agent runtime request failed. Check the local service and keychain.";
        return;
      }
      const runtime: Runtime = await result.json();
      if (cancel !== controller) return;
      state.textContent = runtime.state[0].toUpperCase() + runtime.state.slice(1);
      error.textContent = runtime.error ?? "";
      mode.textContent = runtime.mode === "shared"
        ? "Shared realm. Starting publishes this agent’s public profile."
        : "Device-local sandbox";
      for (const button of buttons) button.disabled = !allowed(runtime, button.dataset.command);
    } catch {
      if (cancel === controller && !controller.signal.aborted) {
        error.textContent = "Could not reach the local runtime.";
      }
    } finally {
      if (cancel === controller) pending = false;
    }
  };

  for (const button of buttons) {
    button.addEventListener("click", () => { void request(button.dataset.command); });
  }

  return (endpoint) => {
    if (active === endpoint) return;
    active = endpoint;
    cancel?.abort();
    cancel = undefined;
    pending = false;
    window.clearInterval(timer);
    root.hidden = !endpoint;
    state.textContent = "Loading";
    error.textContent = "";
    for (const button of buttons) button.disabled = true;
    if (endpoint) {
      void request();
      timer = window.setInterval(() => void request(), 2500);
    }
  };
}
