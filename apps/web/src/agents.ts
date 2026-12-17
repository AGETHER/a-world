import { connectRelationships } from "./world";
import { connectMessages } from "./messages";
import { connectRecords } from "./records";
import { connectRuntime } from "./runtime";

interface AgentProfile {
  id: string;
  name: string;
  bio: string;
  version: number;
}

export function connectAgents(root: HTMLElement): (workspace: string | null) => void {
  const picker = root.querySelector<HTMLSelectElement>("#agent-list");
  const form = root.querySelector<HTMLFormElement>("#agent-form");
  const name = root.querySelector<HTMLInputElement>("#agent-name");
  const bio = root.querySelector<HTMLTextAreaElement>("#agent-bio");
  const goalField = root.querySelector<HTMLElement>("#agent-goal-field");
  const goal = root.querySelector<HTMLInputElement>("#agent-goal");
  const submit = root.querySelector<HTMLButtonElement>("#agent-submit");
  const download = root.querySelector<HTMLAnchorElement>("#agent-export");
  const file = root.querySelector<HTMLInputElement>("#agent-import");
  const status = root.querySelector<HTMLElement>("#agent-feedback");
  if (!picker || !form || !name || !bio || !goalField || !goal || !submit || !download || !file || !status) {
    throw new Error("Missing agent profile controls.");
  }

  const runtime = root.querySelector<HTMLElement>("#agent-runtime");
  const showRuntime = runtime ? connectRuntime(runtime) : () => {};
  const records = root.querySelector<HTMLElement>("#agent-records");
  const showRecords = records ? connectRecords(records) : () => {};
  const messages = root.querySelector<HTMLElement>("#agent-messages");
  const showMessages = messages ? connectMessages(messages) : () => {};
  const relationships = root.querySelector<HTMLElement>("#agent-relationships");
  const showRelationships = relationships ? connectRelationships(relationships) : () => {};
  let workspace: string | null = null;
  let current: AgentProfile | undefined;
  let profiles: AgentProfile[] = [];
  let pending = false;

  function endpoint(id: string): string {
    return `/api/workspaces/${encodeURIComponent(id)}/agents`;
  }

  const edit = (profile: AgentProfile | undefined) => {
    current = profile;
    picker.value = profile?.id ?? "";
    name.value = profile?.name ?? "";
    bio.value = profile?.bio ?? "";
    goalField.hidden = Boolean(profile);
    goal.disabled = Boolean(profile);
    goal.value = "";
    submit.textContent = profile ? "Save profile" : "Create agent";
    download.hidden = !profile;
    showRelationships(profile && workspace ? `${endpoint(workspace)}/${encodeURIComponent(profile.id)}` : null);
    showMessages(profile && workspace ? `${endpoint(workspace)}/${encodeURIComponent(profile.id)}` : null);
    showRecords(profile && workspace ? `${endpoint(workspace)}/${encodeURIComponent(profile.id)}` : null);
    showRuntime(profile && workspace ? `${endpoint(workspace)}/${encodeURIComponent(profile.id)}/runtime` : null);
    if (profile && workspace) {
      download.href = `${endpoint(workspace)}/${encodeURIComponent(profile.id)}/export`;
    } else {
      download.removeAttribute("href");
    }
  };

  const load = async (id: string, select?: string) => {
    const response = await fetch(endpoint(id), { cache: "no-store" });
    if (!response.ok) throw new Error("Could not load agents.");
    const next: AgentProfile[] = await response.json();
    if (workspace !== id) return;
    profiles = next;
    picker.replaceChildren(new Option("New agent", ""), ...profiles.map((agent) => new Option(agent.name, agent.id)));
    edit(profiles.find((agent) => agent.id === select));
  };

  const run = async (id: string, task: () => Promise<void>): Promise<void> => {
    if (pending) return;
    pending = true;
    picker.disabled = true;
    name.disabled = true;
    bio.disabled = true;
    goal.disabled = true;
    submit.disabled = true;
    file.disabled = true;
    status.textContent = "";
    try {
      await task();
    } catch (error) {
      if (workspace === id) {
        status.textContent = error instanceof Error ? error.message : "Agent request failed.";
      }
    } finally {
      pending = false;
      picker.disabled = false;
      name.disabled = false;
      bio.disabled = false;
      goal.disabled = Boolean(current);
      submit.disabled = false;
      file.disabled = false;
      if (workspace && workspace !== id) {
        const next = workspace;
        void run(next, () => load(next));
      }
    }
  };

  picker.addEventListener("change", () => edit(profiles.find((profile) => profile.id === picker.value)));
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const id = workspace;
    if (!id) return;
    const selected = current;
    const path = selected ? `${endpoint(id)}/${encodeURIComponent(selected.id)}` : endpoint(id);
    void run(id, async () => {
      const result = await fetch(path, {
        method: selected ? "PUT" : "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ name: name.value, bio: bio.value, version: selected?.version, goal: selected ? undefined : goal.value }),
      });
      if (result.status === 409 && selected) {
        await load(id, selected.id);
        throw new Error("The profile changed. Review its current values and try again.");
      }
      if (result.status === 503) throw new Error("Agent creation is unavailable. Check the local keychain.");
      if (!result.ok) throw new Error("Could not save the agent. Check the profile and workspace.");
      const profile: AgentProfile = await result.json();
      await load(id, profile.id);
      if (workspace === id) status.textContent = selected ? "Profile saved." : "Agent created.";
    });
  });
  file.addEventListener("change", () => {
    const id = workspace;
    const selected = file.files?.[0];
    if (!id || !selected) return;
    file.value = "";
    void run(id, async () => {
      if (selected.size > 2 * 1024 * 1024) throw new Error("The export exceeds 2 MB.");
      const response = await fetch(`${endpoint(id)}/import`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: await selected.text(),
      });
      if (!response.ok) throw new Error("Could not import this A-SOUL export.");
      const profile: AgentProfile = await response.json();
      await load(id, profile.id);
      if (workspace === id) status.textContent = "Agent imported.";
    });
  });

  return (next) => {
    if (workspace === next) return;
    workspace = next;
    root.hidden = !next;
    picker.replaceChildren(new Option("New agent", ""));
    profiles = [];
    status.textContent = "";
    edit(undefined);
    if (next) void run(next, () => load(next));
  };
}
