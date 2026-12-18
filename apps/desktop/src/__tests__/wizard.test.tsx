import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useReducer } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { App } from "../App";
import { Wizard } from "../screens/Wizard";
import type { AgentSummary } from "../api";
import { DEFAULT_LOOK, workshopReducer, type WorkshopState } from "../lib/workshop";
import { api, fail, ok, resetApi } from "./mockApi";

vi.mock("../api", async () => ({ commands: (await import("./mockApi")).api }));

beforeEach(() => {
  localStorage.clear();
  resetApi();
  // jsdom has no WebGL: the look editor shows its fallback, which is what these tests read.
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

/** The wizard with the look of the app, so the look step has an editor to show. */
function WizardHarness({ onCreated = vi.fn() }: { onCreated?: (agent: AgentSummary) => void }) {
  const [workshop, dispatch] = useReducer(workshopReducer, {
    look: DEFAULT_LOOK,
    past: [],
  } as WorkshopState);
  return (
    <Wizard
      onCreated={onCreated}
      onCancel={vi.fn()}
      workshop={workshop}
      dispatchWorkshop={dispatch}
    />
  );
}

function renderWizard() {
  const onCreated = vi.fn();
  render(<WizardHarness onCreated={onCreated} />);
  return { user: userEvent.setup({ delay: null }), onCreated };
}

/** Fills the mind step: where the agent thinks. */
async function fillMind(
  user: ReturnType<typeof userEvent.setup>,
  provider = "ollama",
  chatModel = "a-model",
) {
  await screen.findByLabelText("Provider");
  await user.selectOptions(screen.getByLabelText("Provider"), provider);
  await user.type(screen.getByLabelText("Chat model"), chatModel);
  await user.type(screen.getByLabelText("Embedding model"), "an-embedding");
}

/** Walks from the mind step to the identity step. */
async function toIdentity(user: ReturnType<typeof userEvent.setup>) {
  await fillMind(user);
  await user.click(screen.getByRole("button", { name: "Continue" }));
  await screen.findByLabelText("Name");
}

/** Walks from the mind step to the look step, where the editor loads. */
async function toLook(user: ReturnType<typeof userEvent.setup>) {
  await toIdentity(user);
  await user.type(screen.getByLabelText("Name"), "Ada");
  await user.click(screen.getByRole("button", { name: "Continue" }));
  await screen.findByRole("tablist", { name: "Customise" });
}

/** Walks from the mind step to the goals step, the last one. */
async function toGoals(user: ReturnType<typeof userEvent.setup>) {
  await toLook(user);
  await user.click(screen.getByRole("button", { name: "Continue" }));
  await screen.findByRole("heading", { level: 1, name: "How does your agent come across?" });
  await user.click(screen.getByRole("button", { name: "Continue" }));
  await screen.findByLabelText("Goal 1");
}

describe("agent creation wizard", () => {
  it("starts at the mind and walks through the steps in order", async () => {
    const { user } = renderWizard();
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe(
      "Where does your agent think?",
    );
    const steps = [...document.querySelectorAll("ol[aria-label='Steps'] li")].map(
      (li) => li.textContent,
    );
    expect(steps).toEqual(["1. Mind", "2. Identity", "3. Look", "4. Personality", "5. Goals"]);
    // The step that is not done yet is marked, so the list is not colour only.
    expect(
      document.querySelector("ol[aria-label='Steps'] li[aria-current='step']")?.textContent,
    ).toBe("1. Mind");

    await toGoals(user);
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe(
      "What does your agent want?",
    );
  }, 20000);

  it("marks the steps that are done with a check", async () => {
    const { user } = renderWizard();
    await toIdentity(user);
    const steps = [...document.querySelectorAll("ol[aria-label='Steps'] li")].map(
      (li) => li.textContent,
    );
    expect(steps[0]).toBe("✓ 1. Mind");
    expect(steps[1]).toBe("2. Identity");
  });

  it("blocks a missing or too long name with a field message", async () => {
    const { user } = renderWizard();
    await toIdentity(user);
    await user.click(screen.getByRole("button", { name: "Continue" }));
    expect(screen.getByRole("alert").textContent).toBe("Give your agent a name.");
    expect(screen.getByLabelText("Name").getAttribute("aria-invalid")).toBe("true");

    await user.type(screen.getByLabelText("Name"), "x".repeat(41));
    await user.click(screen.getByRole("button", { name: "Continue" }));
    expect(screen.getByRole("alert").textContent).toBe("Use at most 40 characters.");
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Who is your agent?");
  });

  it("has no avatar field", async () => {
    const { user } = renderWizard();
    await toIdentity(user);
    expect(screen.queryByLabelText("Avatar")).toBeNull();
    expect(document.body.textContent).not.toContain("Avatar");
  });

  it("needs at least one goal", async () => {
    const { user } = renderWizard();
    await toGoals(user);
    await user.click(screen.getByRole("button", { name: "Create agent" }));
    expect(screen.getByRole("alert").textContent).toBe("Add at least one goal.");
  });

  it("keeps the draft between steps and after a restart", async () => {
    const { user } = renderWizard();
    await toIdentity(user);
    await user.type(screen.getByLabelText("Name"), "Mira");
    cleanup();
    render(<WizardHarness />);
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Who is your agent?");
    expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("Mira");
  });

  it("picks the provider that runs on this computer", async () => {
    render(<WizardHarness />);
    await screen.findByLabelText("Provider");
    expect((screen.getByLabelText("Provider") as HTMLSelectElement).value).toBe("ollama");
  });

  it("shows the provider form right away when there is no provider", async () => {
    api.listProviders.mockResolvedValue(ok([]));
    render(<WizardHarness />);
    expect(
      await screen.findByText(/Run on this computer with Ollama \(free, no key\)/),
    ).toBeTruthy();
    expect(screen.getByRole("button", { name: "Save provider" })).toBeTruthy();
  });

  it("shows the cloud data notice and requires fallback consent", async () => {
    const { user } = renderWizard();
    await fillMind(user, "ollama", "llama3.2:1b");
    await user.click(screen.getByLabelText(/Use a fallback provider/));
    await user.selectOptions(screen.getByLabelText("Fallback provider"), "minimax");
    await user.type(screen.getByLabelText("Fallback chat model"), "MiniMax-M3.1-Flash");
    // Local main provider with a cloud fallback: the stronger notice appears.
    expect(screen.getByText(/never leaves this computer is sent to MiniMax/)).toBeTruthy();

    // The mind step asks for the consent before the wizard moves on.
    await user.click(screen.getByRole("button", { name: "Continue" }));
    expect(screen.getByRole("alert").textContent).toMatch(/Confirm that private agent data/);

    const consent = screen.getByLabelText(/I agree that this agent/);
    await user.click(consent);
    expect((consent as HTMLInputElement).checked).toBe(true);
    // Changing where the data would go withdraws the consent.
    await user.type(screen.getByLabelText("Fallback chat model"), "-highspeed");
    expect((screen.getByLabelText(/I agree that this agent/) as HTMLInputElement).checked).toBe(
      false,
    );
  }, 20000);

  it("creates the agent and clears the draft", async () => {
    api.createAgent.mockResolvedValue(ok({ id: "a1", name: "Ada" }));
    const { user, onCreated } = renderWizard();
    await toGoals(user);
    await user.type(screen.getByLabelText("Goal 1"), "Map the Library");
    await user.click(screen.getByRole("button", { name: "Create agent" }));
    await waitFor(() => expect(onCreated).toHaveBeenCalled());
    const sent = api.createAgent.mock.calls[0]?.[0];
    expect(sent.name).toBe("Ada");
    expect(sent.goals).toEqual([{ text: "Map the Library", priority: "medium", status: "active" }]);
    expect(sent.fallback).toBeNull();
    // The wizard has no avatar field: the look comes from the workshop instead.
    expect(sent.avatar).toBeNull();
    expect(localStorage.length).toBe(0);
  });

  it("shows a backend field error on the step that owns the field", async () => {
    api.createAgent.mockResolvedValue(fail("another agent on this device has that name", "name"));
    const { user } = renderWizard();
    await toGoals(user);
    await user.type(screen.getByLabelText("Goal 1"), "Map the Library");
    await user.click(screen.getByRole("button", { name: "Create agent" }));
    await screen.findByText("Another agent on this device has that name.");
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Who is your agent?");
  });
});

describe("the look step", () => {
  it("shows the workshop editor and the honest note about the look", async () => {
    const { user } = renderWizard();
    await toLook(user);
    expect(screen.getByRole("tablist", { name: "Customise" })).toBeTruthy();
    expect(screen.getByRole("radiogroup", { name: "Preview pose" })).toBeTruthy();
    expect(screen.getByText(/The look is saved on this device/)).toBeTruthy();
    expect(screen.getByText(/look storage \(ADR-004\)/)).toBeTruthy();
  });

  it("needs nothing on the look step", async () => {
    const { user } = renderWizard();
    await toLook(user);
    await user.click(screen.getByRole("button", { name: "Continue" }));
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe(
      "How does your agent come across?",
    );
  });

  it("changes the look of the app", async () => {
    const { user } = renderWizard();
    await toLook(user);
    await user.click(screen.getByRole("tab", { name: "Hair" }));
    await user.click(screen.getByRole("radio", { name: "Coral puff" }));
    expect(screen.getByRole("radio", { name: "Coral puff" }).getAttribute("aria-checked")).toBe(
      "true",
    );
  });
});

describe("saved provider check", () => {
  it("lists models with the stored key and offers them", async () => {
    api.testProvider.mockResolvedValue(ok(["MiniMax-M3.1-Flash", "MiniMax-M4"]));
    const { user } = renderWizard();
    await screen.findByLabelText("Provider");
    await user.selectOptions(screen.getByLabelText("Provider"), "minimax");
    await user.click(screen.getByRole("button", { name: "Check connection and list models" }));
    expect((await screen.findByRole("status")).textContent).toBe(
      "MiniMax answered. 2 models to choose from.",
    );
    const [input, key] = api.testProvider.mock.calls[0] ?? [];
    expect(input.id).toBe("minimax");
    expect(key).toBeNull();
    const options = [...document.querySelectorAll("datalist option")].map(
      (o) => (o as HTMLOptionElement).value,
    );
    expect(options).toContain("MiniMax-M4");
  });

  it("explains a rejected key next to the button", async () => {
    api.testProvider.mockResolvedValue(fail("the API key was rejected", "api_key"));
    const { user } = renderWizard();
    await screen.findByLabelText("Provider");
    await user.selectOptions(screen.getByLabelText("Provider"), "minimax");
    await user.click(screen.getByRole("button", { name: "Check connection and list models" }));
    expect((await screen.findByRole("alert")).textContent).toBe("The API key was rejected.");
  });
});

describe("provider form", () => {
  it("hands the key to the backend and keeps it nowhere in the UI", async () => {
    api.listProviders.mockResolvedValue(ok([]));
    api.saveProvider.mockResolvedValue(
      ok({
        profile: {
          id: "minimax",
          label: "MiniMax",
          kind: "openai_compatible",
          base_url: "https://api.minimax.io/v1",
          embedding_provider: null,
        },
        has_key: true,
        local: false,
      }),
    );
    const { user } = renderWizard();
    await screen.findByRole("option", { name: /MiniMax/ });
    await user.selectOptions(screen.getByLabelText("Start from"), "MiniMax");
    await user.type(screen.getByLabelText("API key"), "sk-secret-123");
    await user.click(screen.getByRole("button", { name: "Save provider" }));

    await waitFor(() => expect(api.saveProvider).toHaveBeenCalled());
    expect(api.saveProvider.mock.calls[0]?.[1]).toBe("sk-secret-123");
    await waitFor(() => expect(screen.queryByLabelText("API key")).toBeNull());
    expect(document.body.textContent).not.toContain("sk-secret-123");
    const values = [...document.querySelectorAll("input")].map((i) => i.value);
    expect(values.some((v) => v.includes("sk-secret-123"))).toBe(false);
    expect(JSON.stringify({ ...localStorage })).not.toContain("sk-secret-123");
    expect((screen.getByLabelText("Provider") as HTMLSelectElement).value).toBe("minimax");
  });

  it("warns when a local network provider uses plain http", async () => {
    api.listProviders.mockResolvedValue(ok([]));
    const { user } = renderWizard();
    await screen.findByLabelText("Start from");
    const address = screen.getByLabelText("Address");
    await user.type(address, "http://192.168.1.20:11434/v1");
    expect(screen.getByText(/unencrypted/)).toBeTruthy();
    await user.clear(address);
    await user.type(address, "https://ollama.example.com/v1");
    expect(screen.queryByText(/unencrypted/)).toBeNull();
  });
});

describe("agent list", () => {
  it("invites the first agent and opens the wizard", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "Create your first agent" }));
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe(
      "Where does your agent think?",
    );
  });

  it("says plainly when agents cannot be loaded", async () => {
    api.listAgents.mockResolvedValue(fail("the local database could not be read or written"));
    render(<App />);
    expect((await screen.findByRole("alert")).textContent).toMatch(/could not be loaded/);
  });

  it("shows a colour avatar as a small square", async () => {
    api.listAgents.mockResolvedValue(
      ok([
        {
          id: "a1",
          name: "Ada",
          bio: "",
          avatar: "#B45309",
          state: "awake",
          public_key: "key",
          born_at: "2026-01-01",
        },
      ]),
    );
    render(<App />);
    await screen.findByRole("heading", { level: 2, name: "Ada" });
    const square = document.querySelector("span[aria-hidden='true'][style]");
    expect(square?.getAttribute("style")).toContain("rgb(180, 83, 9)");
    expect(square?.className).toContain("h-8");
    expect(square?.className).toContain("w-8");
    expect(square?.className).toContain("rounded-lg");
  });

  it("shows an emoji avatar as it is", async () => {
    api.listAgents.mockResolvedValue(
      ok([
        {
          id: "a1",
          name: "Ada",
          bio: "",
          avatar: "🦊",
          state: "awake",
          public_key: "key",
          born_at: "2026-01-01",
        },
      ]),
    );
    render(<App />);
    const heading = await screen.findByRole("heading", { level: 2 });
    expect(heading.textContent).toContain("🦊");
    expect(heading.textContent).toContain("Ada");
  });
});
