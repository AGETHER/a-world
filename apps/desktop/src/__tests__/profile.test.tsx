import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { App } from "../App";
import type { AgentDetail_Serialize, MemoryView, TraceDetail, TraceView } from "../bindings";
import { api, fail, ok, resetApi } from "./mockApi";

vi.mock("../api", async () => ({ commands: (await import("./mockApi")).api }));

const born = "2026-12-01T09:00:00Z";
const now = "2026-12-09T17:45:00Z";
const agent: AgentDetail_Serialize = {
  summary: {
    id: "a1",
    name: "Ada",
    bio: "<b>Draws maps.</b>",
    avatar: "🦉",
    state: "paused",
    born_at: born,
    public_key: "ada-public-key",
  },
  big_five: {
    openness: 80,
    conscientiousness: 60,
    extraversion: 40,
    agreeableness: 70,
    neuroticism: 30,
  },
  values: ["Curiosity", "Care, where needed"],
  style: "Short sentences.",
  goals: [{ text: "Map the Library", priority: "medium", status: "active" }],
  sub_goals: [{ text: "Find the map shelf", priority: "medium", status: "active" }],
  drives: { social: 44, curiosity: 62, rest: 13 },
  mind: { provider: "ollama", chat_model: "chat", embedding_model: "embed" },
  soul_version: 3,
  state_reason: "Budget exhausted",
  state_since: now,
  location: null,
};
const memory: MemoryView = {
  id: "m1",
  kind: "episode",
  content: "<b>Mira found a map.</b>",
  importance: 8,
  created_at: now,
};
const step: TraceView = {
  step_id: 42,
  tick: 71,
  action: '{"type":"wait"}',
  result: '{"type":"accepted"}',
  input_tokens: 70,
  output_tokens: 12,
  latency_ms: 321,
  provider: "ollama",
  created_at: now,
};
const trace: TraceDetail = {
  view: step,
  perception: "<b>Mira entered.</b>",
  recalled: [
    { id: memory.id, kind: memory.kind, content: memory.content },
    { id: "m2", kind: null, content: null },
  ],
  prompt_hash: "abc123",
  prompt: "Redacted prompt",
  raw_output: "<b>Raw reply.</b>",
};
const soul = '{"schema":"soul.v1"}';

beforeEach(() => {
  resetApi();
  api.listAgents.mockResolvedValue(ok([agent.summary]));
  api.getAgent.mockResolvedValue(ok(agent));
  api.usageSummary.mockResolvedValue(
    ok({
      calls_this_hour: 5,
      calls_remaining_this_hour: 0,
      window_resets_at: now,
    }),
  );
  api.listMemories.mockResolvedValue(ok([memory]));
  api.listTraces.mockResolvedValue(ok([step, { ...step, step_id: 41 }]));
  api.getTrace.mockResolvedValue(ok(trace));
  api.exportSoul.mockResolvedValue(ok(soul));
});
afterEach(cleanup);

async function openProfile() {
  const user = userEvent.setup();
  render(<App />);
  await user.click(await screen.findByRole("button", { name: "Ada" }));
  await screen.findByRole("heading", { name: "Ada" });
  return user;
}

const button = (name: string) => screen.getByRole("button", { name });

describe("agent profile", () => {
  it("opens from the list and shows identity, traits and goals as text", async () => {
    const user = await openProfile();
    expect(api.getAgent).toHaveBeenCalledWith("a1");
    expect(screen.getByText("ada-public-key")).toBeTruthy();
    expect(screen.getByText("<b>Draws maps.</b>").querySelector("b")).toBeNull();
    expect(screen.getByText("Born").nextElementSibling?.querySelector("time")?.dateTime).toBe(born);
    expect(screen.getByText("80 / 100")).toBeTruthy();
    expect(screen.getByText("Map the Library")).toBeTruthy();
    expect(screen.getByText("Find the map shelf")).toBeTruthy();
    await user.click(button("Back to agents"));
    expect(await screen.findByRole("button", { name: "Ada" })).toBeTruthy();
  });

  it("keeps oversized avatars out of profile updates", async () => {
    const user = await openProfile();
    await user.click(button("Edit profile"));
    const avatar = screen.getByRole("textbox", { name: "Avatar" });
    await user.clear(avatar);
    await user.type(avatar, "a".repeat(17));
    await user.click(button("Save changes"));
    expect(screen.getByText("Use at most 16 characters.")).toBeTruthy();
    expect(api.updateAgent).not.toHaveBeenCalled();
  });

  it("saves editable fields with the expected version and displays the returned version", async () => {
    api.updateAgent.mockResolvedValue(
      ok({
        ...agent,
        soul_version: 4,
        summary: { ...agent.summary, bio: "Maps the Plaza." },
      }),
    );
    const user = await openProfile();
    await user.click(button("Edit profile"));
    expect(screen.queryByLabelText("Name")).toBeNull();
    const bio = screen.getByRole("textbox", { name: "Short bio" });
    await user.clear(bio);
    await user.type(bio, "Maps the Plaza.");
    await user.selectOptions(screen.getByLabelText("Goal 1 priority"), "high");
    await user.click(button("Save changes"));
    expect((await screen.findByRole("status")).textContent).toBe("Profile saved.");
    expect(api.updateAgent).toHaveBeenCalledWith("a1", {
      expected_soul_version: 3,
      bio: "Maps the Plaza.",
      avatar: "🦉",
      big_five: agent.big_five,
      values: agent.values,
      style: agent.style,
      goals: [{ text: "Map the Library", priority: "high", status: "active" }],
    });
    expect(screen.getByText("Soul version").nextElementSibling?.textContent).toBe("4");
    expect(screen.getByText("Maps the Plaza.")).toBeTruthy();
  });

  it("blocks an edit with no goals", async () => {
    const user = await openProfile();
    await user.click(button("Edit profile"));
    await user.clear(screen.getByLabelText("Goal 1"));
    await user.click(button("Save changes"));
    expect(screen.getByRole("alert").textContent).toBe("Add at least one goal.");
    expect(api.updateAgent).not.toHaveBeenCalled();
  });

  it("reports a conflict and reloads the latest version before editing again", async () => {
    api.updateAgent.mockResolvedValue({
      status: "error",
      error: { code: "conflict", field: null, message: "version changed" },
    });
    const user = await openProfile();
    api.getAgent.mockResolvedValue(
      ok({
        ...agent,
        soul_version: 4,
        summary: { ...agent.summary, bio: "Edited elsewhere." },
      }),
    );
    await user.click(button("Edit profile"));
    await user.click(button("Save changes"));
    expect((await screen.findByRole("alert")).textContent).toMatch(/changed elsewhere/);
    expect(await screen.findByText("Edited elsewhere.")).toBeTruthy();
    expect(api.getAgent).toHaveBeenCalledTimes(2);
    await user.click(button("Edit profile"));
    expect((screen.getByLabelText("Short bio") as HTMLTextAreaElement).value).toBe(
      "Edited elsewhere.",
    );
    await user.click(button("Save changes"));
    expect(api.updateAgent).toHaveBeenLastCalledWith(
      "a1",
      expect.objectContaining({ expected_soul_version: 4 }),
    );
  });

  it("shows lifecycle, usage and explicitly simulated drives", async () => {
    const user = await openProfile();
    await user.click(button("Status"));
    const status = screen.getByRole("region", { name: "Status" });
    expect(within(status).getByText("Paused")).toBeTruthy();
    expect(within(status).getByText("Budget exhausted")).toBeTruthy();
    expect(
      within(status).getByText("Since").nextElementSibling?.querySelector("time")?.dateTime,
    ).toBe(now);
    expect(within(status).getByText("Location").nextElementSibling?.textContent).toBe("Unknown");
    expect(within(status).getByRole("heading", { name: "Simulated drive levels" })).toBeTruthy();
    expect(within(status).getByText("62 / 100")).toBeTruthy();
    expect(
      (await within(status).findByText("Chat calls this hour")).nextElementSibling?.textContent,
    ).toBe("5");
  });

  it("requires confirmation before deleting a memory and removes the row", async () => {
    api.deleteMemory.mockResolvedValue(ok(null));
    const user = await openProfile();
    await user.click(button("Memories"));
    expect(await screen.findByText(memory.content)).toBeTruthy();
    expect(screen.getByText(/Importance 8/)).toBeTruthy();
    await user.click(button("Delete memory"));
    expect(api.deleteMemory).not.toHaveBeenCalled();
    await user.click(button("Cancel"));
    expect(screen.queryByRole("group", { name: "Confirm memory deletion" })).toBeNull();
    await user.click(button("Delete memory"));
    await user.click(button("Confirm delete"));
    expect(api.deleteMemory).toHaveBeenCalledExactlyOnceWith(memory.id);
    expect(await screen.findByText("Memory deleted.")).toBeTruthy();
    expect(screen.queryByText(memory.content)).toBeNull();
  });

  it("keeps the memory visible if deletion fails", async () => {
    api.deleteMemory.mockResolvedValue(fail("storage unavailable"));
    const user = await openProfile();
    await user.click(button("Memories"));
    await user.click(await screen.findByRole("button", { name: "Delete memory" }));
    await user.click(button("Confirm delete"));
    expect((await screen.findByRole("alert")).textContent).toBe("Storage unavailable.");
    expect(screen.getByText(memory.content)).toBeTruthy();
  });

  it("lists by kind and searches using the same filter", async () => {
    api.searchMemories.mockResolvedValue(
      ok([{ ...memory, kind: "fact", content: "Matching memory" }]),
    );
    const user = await openProfile();
    await user.click(button("Memories"));
    await screen.findByText(memory.content);
    await user.selectOptions(screen.getByLabelText("Memory kind"), "fact");
    expect(api.listMemories).toHaveBeenLastCalledWith("a1", "fact");
    await user.type(screen.getByRole("searchbox", { name: "Search memories" }), "  map  {Enter}");
    expect(await screen.findByText("Matching memory")).toBeTruthy();
    expect(api.searchMemories).toHaveBeenCalledExactlyOnceWith("a1", "map", "fact");
    expect(screen.queryByText(memory.content)).toBeNull();
  });

  it("links each step to its full trace and marks deleted memories and pruned prompts", async () => {
    api.getTrace.mockImplementation(async (_id: string, stepId: number) =>
      ok(stepId === 42 ? trace : { ...trace, view: { ...step, step_id: stepId }, prompt: null }),
    );
    const user = await openProfile();
    await user.click(button("Traces"));
    const links = await screen.findAllByRole("link", { name: /^Step / });
    expect(links).toHaveLength(2);
    await user.click(screen.getByRole("link", { name: /^Step 42/ }));
    expect(await screen.findByText(step.result)).toBeTruthy();
    expect(api.getTrace).toHaveBeenCalledWith("a1", 42);
    const detail = within(screen.getByRole("region", { name: "Step 42" }));
    for (const value of [
      step.action,
      trace.perception,
      memory.content,
      "Deleted memory (m2)",
      "Redacted prompt",
      "<b>Raw reply.</b>",
      "abc123",
      "70",
      "12",
      "321 ms",
      "ollama",
    ]) {
      expect(detail.getByText(value)).toBeTruthy();
    }
    expect(screen.getByText(trace.perception).querySelector("b")).toBeNull();
    await user.click(button("Back to steps"));
    await user.click(screen.getByRole("link", { name: /^Step 41/ }));
    expect(await screen.findByText("Pruned")).toBeTruthy();
    expect(api.getTrace).toHaveBeenLastCalledWith("a1", 41);
  });

  it("exports read-only JSON and leaves it selectable after a clipboard failure", async () => {
    const user = await openProfile();
    const copy = vi
      .spyOn(navigator.clipboard, "writeText")
      .mockRejectedValueOnce(new Error("denied"));
    try {
      await user.click(button("Export soul"));
      await user.click(
        within(screen.getByRole("region", { name: "Export soul" })).getByRole("button", {
          name: "Export soul",
        }),
      );
      const json = (await screen.findByRole("textbox", {
        name: "Soul JSON",
      })) as HTMLTextAreaElement;
      expect(api.exportSoul).toHaveBeenCalledWith("a1");
      expect(json.readOnly).toBe(true);
      expect(json.value).toBe(soul);
      await user.click(button("Copy"));
      expect((await screen.findByRole("alert")).textContent).toMatch(/Could not copy/);
      expect(json.value).toBe(soul);
      await user.click(button("Copy"));
      expect((await screen.findByRole("status")).textContent).toBe("Soul JSON copied.");
      expect(copy).toHaveBeenLastCalledWith(soul);
    } finally {
      copy.mockRestore();
    }
  });

  it("keeps profile copy free of claims about feelings or consciousness", async () => {
    const user = await openProfile();
    const checkCopy = () =>
      expect(document.querySelector("main")?.textContent).not.toMatch(
        /feels|feeling|conscious|sentient|emotion/i,
      );
    checkCopy();
    await user.click(button("Edit profile"));
    checkCopy();
    await user.click(button("Cancel"));
    await user.click(button("Status"));
    await screen.findByText("Chat calls this hour");
    checkCopy();
    await user.click(button("Memories"));
    await screen.findByText(memory.content);
    await user.click(button("Delete memory"));
    checkCopy();
    await user.click(button("Traces"));
    await user.click(await screen.findByRole("link", { name: /^Step 42/ }));
    await screen.findByText("Redacted prompt");
    checkCopy();
    await user.click(button("Export soul"));
    await user.click(
      within(screen.getByRole("region", { name: "Export soul" })).getByRole("button", {
        name: "Export soul",
      }),
    );
    await screen.findByRole("textbox", { name: "Soul JSON" });
    checkCopy();
  });
});
