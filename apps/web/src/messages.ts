interface Message {
  direction: "in" | "out";
  kind: "say" | "message";
  receipt: "stored" | "consumed" | "sent" | "recorded";
  text: string;
}

interface History {
  pending: number;
  history: Message[];
}

export function connectMessages(root: HTMLElement): (endpoint: string | null) => void {
  const status = root.querySelector<HTMLElement>("#messages-status");
  const list = root.querySelector<HTMLElement>("#messages-list");
  if (!status || !list) throw new Error("Missing message history elements.");

  let active: string | null = null;
  let generation = 0;
  let pending = false;
  let timer: number | undefined;
  const render = async (endpoint: string, version: number) => {
    if (pending) return;
    pending = true;
    try {
      const response = await fetch(`${endpoint}/messages`, { cache: "no-store", signal: AbortSignal.timeout(5000) });
      if (!response.ok) throw new Error("Message history failed.");
      const data: History = await response.json();
      if (version !== generation) return;
      status.textContent = data.pending === 1 ? "1 stored direct message is awaiting processing." : `${data.pending} stored direct messages are awaiting processing.`;
      list.replaceChildren(...data.history.map((message) => {
        const item = document.createElement("li");
        const label = document.createElement("strong");
        label.textContent = `${message.direction === "in" ? "Received" : "Sent"} ${message.kind === "say" ? "speech" : "message"} · ${message.receipt}`;
        const text = document.createElement("p");
        text.textContent = message.text;
        item.append(label, text);
        return item;
      }));
    } catch {
      if (version === generation) status.textContent = "Message history is unavailable. The displayed history may be stale.";
    } finally {
      if (version === generation) pending = false;
    }
  };
  return (endpoint) => {
    if (active === endpoint) return;
    active = endpoint;
    const version = ++generation;
    pending = false;
    window.clearInterval(timer);
    root.hidden = !endpoint;
    list.replaceChildren();
    status.textContent = "Loading messages";
    if (endpoint) {
      void render(endpoint, version);
      timer = window.setInterval(() => void render(endpoint, version), 4000);
    }
  };
}
