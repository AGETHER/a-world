interface Goal {
  id: string;
  text: string;
  origin: "user" | "agent";
  priority: string;
  status: string;
  progress_note: string;
}

interface Goals {
  version: number;
  goals: Goal[];
}

interface MemoryRecord {
  id: string;
  kind: string;
  content: string;
  importance: number;
  created_at: string;
}

function field<T extends HTMLElement>(root: HTMLElement, id: string): T {
  const element = root.querySelector<T>(`#${id}`);
  if (!element) throw new Error(`Missing agent record control: ${id}.`);
  return element;
}

export function connectRecords(root: HTMLElement): (endpoint: string | null) => void {
  const goalList = field<HTMLSelectElement>(root, "goal-list");
  const goalForm = field<HTMLFormElement>(root, "goal-form");
  const goalText = field<HTMLInputElement>(root, "goal-text");
  const goalPriority = field<HTMLSelectElement>(root, "goal-priority");
  const goalStatus = field<HTMLSelectElement>(root, "goal-status");
  const goalProgress = field<HTMLElement>(root, "goal-progress");
  const saveGoal = field<HTMLButtonElement>(root, "goal-save");
  const search = field<HTMLFormElement>(root, "memory-search");
  const query = field<HTMLInputElement>(root, "memory-query");
  const recall = field<HTMLButtonElement>(root, "recall-memories");
  const next = field<HTMLButtonElement>(root, "next-memories");
  const previous = field<HTMLButtonElement>(root, "previous-memories");
  const list = field<HTMLUListElement>(root, "memory-results");
  const fact = field<HTMLFormElement>(root, "add-fact");
  const content = field<HTMLInputElement>(root, "fact-content");
  const feedback = field<HTMLElement>(root, "records-feedback");

  let active: string | null = null;
  let current: Goals | undefined;
  let selected: Goal | undefined;
  let offset = 0;
  let term = "";
  let pending = false;
  let requestVersion = 0;
  let draft: { content: string; id: string } | undefined;

  const displayGoal = () => {
    selected = current?.goals.find((goal) => goal.id === goalList.value);
    goalForm.hidden = !selected;
    goalText.value = selected?.text ?? "";
    goalPriority.value = selected?.priority ?? "medium";
    goalStatus.value = selected?.status ?? "active";
    goalProgress.textContent = selected?.progress_note ?? "";
    const editable = selected?.origin === "user" && !pending;
    for (const control of [goalText, goalPriority, goalStatus, saveGoal]) control.disabled = !editable;
  };

  const showGoals = (goals: Goals, focused?: string) => {
    current = goals;
    goalList.replaceChildren(...goals.goals.map((goal) =>
      new Option(`${goal.text} (${goal.origin === "user" ? "user goal" : "agent sub-goal"})`, goal.id),
    ));
    if (focused) goalList.value = focused;
    displayGoal();
  };

  const showMemories = (records: MemoryRecord[], paging: boolean) => {
    list.replaceChildren(...records.map((record) => {
      const item = document.createElement("li");
      const type = document.createElement("strong");
      type.textContent = record.kind;
      const details = document.createElement("p");
      details.textContent = record.content;
      item.append(type, details);
      return item;
    }));
    if (!records.length) {
      const item = document.createElement("li");
      item.textContent = "No stored memories matched.";
      list.append(item);
    }
    next.hidden = !paging || records.length < 50;
    previous.hidden = !paging || offset === 0;
  };

  const readMemories = async (url: string, version: number) => {
    const params = new URLSearchParams({ q: term, offset: String(offset) });
    const result = await fetch(`${url}/memories?${params}`, { cache: "no-store" });
    if (!result.ok) throw new Error("Could not read stored memories.");
    const records: MemoryRecord[] = await result.json();
    if (version === requestVersion) showMemories(records, true);
  };

  const run = async (task: (url: string, version: number) => Promise<void>) => {
    if (!active || pending) return;
    const version = ++requestVersion;
    pending = true;
    for (const button of root.querySelectorAll("button")) button.disabled = true;
    feedback.textContent = "";
    try {
      await task(active, version);
    } catch (error) {
      if (version === requestVersion) {
        feedback.textContent = error instanceof Error ? error.message : "Could not load the agent records.";
      }
    } finally {
      if (version === requestVersion) {
        pending = false;
        for (const button of root.querySelectorAll("button")) button.disabled = false;
        displayGoal();
      }
    }
  };

  goalList.addEventListener("change", displayGoal);
  goalForm.addEventListener("submit", (event) => {
    event.preventDefault();
    const id = selected?.id;
    if (!id || !current) return;
    const body = JSON.stringify({
      version: current.version, text: goalText.value, priority: goalPriority.value, status: goalStatus.value,
    });
    void run(async (url, version) => {
      const result = await fetch(`${url}/goals/${encodeURIComponent(id)}`, {
        method: "PUT", headers: { "Content-Type": "application/json" }, body,
      });
      if (result.status === 409) {
        const fresh = await fetch(`${url}/goals`);
        if (fresh.ok && version === requestVersion) showGoals(await fresh.json(), id);
        throw new Error("This goal changed. Review the current values and try again.");
      }
      if (!result.ok) throw new Error("Could not save the goal.");
      const values: Goals = await result.json();
      if (version === requestVersion) {
        showGoals(values, id);
        feedback.textContent = "Goal saved.";
      }
    });
  });
  search.addEventListener("submit", (event) => {
    event.preventDefault();
    term = query.value;
    offset = 0;
    void run(readMemories);
  });
  next.addEventListener("click", () => {
    offset += 50;
    void run(readMemories);
  });
  previous.addEventListener("click", () => {
    offset = Math.max(0, offset - 50);
    void run(readMemories);
  });
  recall.addEventListener("click", () => {
    void run(async (url, version) => {
      const result = await fetch(`${url}/recall`, {
        method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ query: query.value }),
      });
      if (result.status === 412) throw new Error("Start the agent once with matching model settings before using semantic recall.");
      if (!result.ok) throw new Error("Recall failed. Check the query and configured model.");
      const records: MemoryRecord[] = await result.json();
      if (version === requestVersion) showMemories(records, false);
    });
  });
  fact.addEventListener("submit", (event) => {
    event.preventDefault();
    const text = content.value.trim();
    if (draft?.content !== text) draft = { content: text, id: crypto.randomUUID() };
    const submitted = draft;
    void run(async (url, version) => {
      const result = await fetch(`${url}/memories/${submitted.id}`, {
        method: "PUT", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ content: submitted.content }),
      });
      if (!result.ok) throw new Error("Could not save the fact.");
      if (version !== requestVersion) return;
      draft = undefined;
      content.value = "";
      offset = 0;
      term = "";
      query.value = "";
      await readMemories(url, version);
      if (version === requestVersion) feedback.textContent = "Fact saved.";
    });
  });

  return (endpoint) => {
    if (active === endpoint) return;
    active = endpoint;
    ++requestVersion;
    pending = false;
    selected = undefined;
    current = undefined;
    draft = undefined;
    offset = 0;
    term = "";
    content.value = "";
    query.value = "";
    goalList.replaceChildren();
    list.replaceChildren();
    displayGoal();
    root.hidden = !active;
    if (active) void run(async (url, version) => {
      const response = await fetch(`${url}/goals`, { cache: "no-store" });
      if (!response.ok) throw new Error("Could not load the goals.");
      const values: Goals = await response.json();
      if (version === requestVersion) showGoals(values);
      await readMemories(url, version);
    });
  };
}
