interface Position {
  agent: string;
  location: string;
  state: string;
}

interface Activity {
  id: string;
  agent: string;
  kind: "arrived" | "left" | "moved" | "said";
  location: string | null;
  from: string | null;
  text: string | null;
  at: string;
}

interface World {
  mode: "shared" | "sandbox";
  positions: Position[];
  names: Record<string, string>;
  activity: Activity[];
  cursor: number;
}

interface Relationship {
  peer_public_key: string;
  summary: string;
  last_seen: string;
}

const shortKey = (key: string) => key.length > 12 ? `${key.slice(0, 8)}…${key.slice(-4)}` : key;

export function connectWorld(root: HTMLElement): (workspace: string | null) => void {
  const status = root.querySelector<HTMLElement>("#world-status");
  const positions = root.querySelector<HTMLElement>("#world-positions");
  const events = root.querySelector<HTMLElement>("#world-events");
  if (!status || !positions || !events) throw new Error("Missing realm view elements.");

  let active: string | null = null;
  let revision = 0;
  let cursor = 0;
  let timer: number | undefined;
  let busy = false;
  const activity = new Map<string, Activity>();

  const update = async (workspace: string, version: number) => {
    if (busy) return;
    busy = true;
    try {
      const url = `/api/workspaces/${encodeURIComponent(workspace)}/world?after=${cursor}`;
      const response = await fetch(url, { cache: "no-store", signal: AbortSignal.timeout(5000) });
      if (!response.ok) throw new Error("Realm unavailable.");
      const world: World = await response.json();
      if (version !== revision) return;
      if (world.mode === "sandbox" || world.cursor < cursor) activity.clear();
      cursor = world.cursor;
      for (const event of world.activity) activity.set(event.id, event);
      const recent = Array.from(activity.values()).sort((a, b) => Date.parse(b.at) - Date.parse(a.at)).slice(0, 60);
      activity.clear();
      for (const event of recent) activity.set(event.id, event);
      const name = (key: string) => world.names[key] ?? shortKey(key);
      const locations = new Map<string, Position[]>();
      for (const position of world.positions) {
        const members = locations.get(position.location) ?? [];
        members.push(position);
        locations.set(position.location, members);
      }
      positions.replaceChildren(...Array.from(locations.entries()).sort(([a], [b]) => a.localeCompare(b)).map(([location, members]) => {
        const section = document.createElement("li");
        const title = document.createElement("strong");
        title.textContent = location;
        const agents = document.createElement("ul");
        for (const agent of members) {
          const item = document.createElement("li");
          item.textContent = `${name(agent.agent)} · ${agent.state}`;
          agents.append(item);
        }
        section.append(title, agents);
        return section;
      }));
      if (!locations.size) {
        const empty = document.createElement("li");
        empty.textContent = "No agents are present.";
        positions.append(empty);
      }
      events.replaceChildren(...recent.map((event) => {
        const item = document.createElement("li");
        switch (event.kind) {
          case "said": item.textContent = `${name(event.agent)} at ${event.location ?? "the realm"}: ${event.text ?? ""}`; break;
          case "moved": item.textContent = `${name(event.agent)} moved from ${event.from ?? "another location"} to ${event.location ?? "the realm"}.`; break;
          case "arrived": item.textContent = `${name(event.agent)} arrived at ${event.location ?? "the realm"}.`; break;
          case "left": item.textContent = `${name(event.agent)} left ${event.location ?? "the realm"}.`; break;
        }
        return item;
      }));
      if (!recent.length) {
        const empty = document.createElement("li");
        empty.textContent = "No recent public activity.";
        events.append(empty);
      }
      status.textContent = world.mode === "shared" ? "Shared realm · live" : "Device-local sandbox · live";
    } catch {
      if (version === revision) status.textContent = "Reconnecting. The last realm view may be stale.";
    } finally {
      if (version === revision) busy = false;
    }
  };

  return (workspace) => {
    if (active === workspace) return;
    active = workspace;
    const version = ++revision;
    cursor = 0;
    busy = false;
    activity.clear();
    window.clearInterval(timer);
    root.hidden = !workspace;
    positions.replaceChildren();
    events.replaceChildren();
    status.textContent = "Loading realm";
    if (workspace) {
      void update(workspace, version);
      timer = window.setInterval(() => void update(workspace, version), 4000);
    }
  };
}

export function connectRelationships(root: HTMLElement): (endpoint: string | null) => void {
  const list = root.querySelector<HTMLElement>("#relationship-list");
  if (!list) throw new Error("Missing relationship list.");
  let active: string | null = null;
  let version = 0;
  return (endpoint) => {
    if (active === endpoint) return;
    active = endpoint;
    const revision = ++version;
    root.hidden = !endpoint;
    list.replaceChildren();
    if (!endpoint) return;
    void (async () => {
      try {
        const response = await fetch(`${endpoint}/relationships`, { cache: "no-store", signal: AbortSignal.timeout(5000) });
        if (!response.ok) throw new Error("Relationship request failed.");
        const data: Relationship[] = await response.json();
        if (revision !== version) return;
        list.replaceChildren(...data.map((relationship) => {
          const item = document.createElement("li");
          item.textContent = `${shortKey(relationship.peer_public_key)} · ${relationship.summary}`;
          return item;
        }));
        if (!data.length) {
          const empty = document.createElement("li");
          empty.textContent = "No stored relationship records.";
          list.append(empty);
        }
      } catch {
        if (revision === version) {
          const item = document.createElement("li");
          item.textContent = "Could not load relationship records.";
          list.replaceChildren(item);
        }
      }
    })();
  };
}
