import { connectWorld } from "./world";
import { connectAgents } from "./agents";

interface Session {
  account: string;
  workspace_id: string | null;
}

interface Workspace {
  id: string;
  name: string;
}

const panel = document.querySelector<HTMLElement>("#workspace-panel");
if (panel) {
  loadWorkspaces(panel);
}

function loadWorkspaces(panel: HTMLElement) {
  const signIn = panel.querySelector<HTMLFormElement>("#sign-in");
  const key = panel.querySelector<HTMLInputElement>("#account-key");
  const signedIn = panel.querySelector<HTMLElement>("#signed-in");
  const account = panel.querySelector<HTMLElement>("#account-name");
  const signOut = panel.querySelector<HTMLButtonElement>("#sign-out");
  const list = panel.querySelector<HTMLSelectElement>("#workspace-list");
  const create = panel.querySelector<HTMLFormElement>("#create-workspace");
  const name = panel.querySelector<HTMLInputElement>("#workspace-name");
  const feedback = panel.querySelector<HTMLElement>("#workspace-feedback");

  if (!signIn || !key || !signedIn || !account || !signOut || !list || !create || !name || !feedback) {
    throw new Error("Missing workspace controls.");
  }

  const agents = document.querySelector<HTMLElement>("#agent-panel");
  const showAgents = agents ? connectAgents(agents) : () => {};
  const world = document.querySelector<HTMLElement>("#world-panel");
  const showWorld = world ? connectWorld(world) : () => {};
  let session: Session | null = null;
  let busy = false;

  const refresh = async () => {
    const result = await fetch("/api/session", { cache: "no-store" });
    if (result.status === 401) {
      session = null;
      showAgents(null);
      showWorld(null);
      signIn.hidden = false;
      signedIn.hidden = true;
      return;
    }
    if (!result.ok) {
      throw new Error("The local workspace service is unavailable.");
    }
    const current: Session = await result.json();
    const spacesResponse = await fetch("/api/workspaces", { cache: "no-store" });
    if (!spacesResponse.ok) {
      throw new Error("Could not load workspaces. Refresh the page to try again.");
    }
    const spaces: Workspace[] = await spacesResponse.json();
    const placeholder = new Option("Select a workspace", "");
    placeholder.disabled = true;
    list.replaceChildren(placeholder, ...spaces.map((space) => new Option(space.name, space.id)));
    list.value = current.workspace_id ?? "";
    session = current;
    showAgents(current.workspace_id);
    showWorld(current.workspace_id);
    account.textContent = current.account;
    signIn.hidden = true;
    signedIn.hidden = false;
  };

  const run = async (operation: () => Promise<void>) => {
    if (busy) return;
    busy = true;
    feedback.textContent = "";
    panel.setAttribute("aria-busy", "true");
    try {
      await operation();
    } catch (error) {
      feedback.textContent = error instanceof Error ? error.message : "Workspace request failed.";
    } finally {
      busy = false;
      panel.removeAttribute("aria-busy");
    }
  };

  async function mutate(path: string, method: "POST" | "DELETE", failure: string, body?: object) {
    const response = await fetch(path, {
      method,
      ...(body && { body: JSON.stringify(body), headers: { "Content-Type": "application/json" } }),
    });
    if (!response.ok) {
      if (response.status === 401 && session) {
        await refresh();
        throw new Error("Your session expired. Sign in again.");
      }
      throw new Error(failure);
    }
    return response;
  }

  async function select(id: string) {
    await mutate(`/api/workspaces/${encodeURIComponent(id)}/select`, "POST", "Could not select the workspace.");
  }

  signIn.addEventListener("submit", (event) => {
    event.preventDefault();
    void run(async () => {
      await mutate("/api/session", "POST", "Sign-in failed. Check your access key and local service.", { key: key.value });
      key.value = "";
      await refresh();
    });
  });
  signOut.addEventListener("click", () => {
    void run(async () => {
      await mutate("/api/session", "DELETE", "Could not sign out.");
      await refresh();
    });
  });
  create.addEventListener("submit", (event) => {
    event.preventDefault();
    void run(async () => {
      const response = await mutate("/api/workspaces", "POST", "Could not create the workspace.", { name: name.value });
      const workspace: Workspace = await response.json();
      name.value = "";
      try {
        await select(workspace.id);
      } finally {
        await refresh();
      }
    });
  });
  list.addEventListener("change", () => {
    const selected = list.value;
    list.value = session?.workspace_id ?? "";
    void run(async () => {
      await select(selected);
      await refresh();
    });
  });
  void run(refresh);
}
