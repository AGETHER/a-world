import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { App } from "../App";
import { Wizard } from "../screens/Wizard";
import { api, fail, ok, resetApi } from "./mockApi";

vi.mock("../api", async () => ({ commands: (await import("./mockApi")).api }));

beforeEach(() => {
  localStorage.clear();
  resetApi();
});
afterEach(cleanup);

function renderWizard() {
  const onCreated = vi.fn();
  render(<Wizard onCreated={onCreated} onCancel={vi.fn()} />);
  return { user: userEvent.setup(), onCreated };
}

async function fillIdentity(user: ReturnType<typeof userEvent.setup>, name = "Ada") {
  await user.type(screen.getByLabelText("Name"), name);
  await user.click(screen.getByRole("button", { name: "Continue" }));
}

async function toMindStep(user: ReturnType<typeof userEvent.setup>) {
  await fillIdentity(user);
  await user.click(screen.getByRole("button", { name: "Continue" }));
  await user.type(screen.getByLabelText("Goal 1"), "Map the Library");
  await user.click(screen.getByRole("button", { name: "Continue" }));
  await screen.findByLabelText("Provider");
}

describe("agent creation wizard", () => {
  it("blocks a missing or too long name with a field message", async () => {
    const { user } = renderWizard();
    await user.click(screen.getByRole("button", { name: "Continue" }));
    expect(screen.getByRole("alert").textContent).toBe("Give your agent a name.");
    expect(screen.getByLabelText("Name").getAttribute("aria-invalid")).toBe("true");

    await user.type(screen.getByLabelText("Name"), "x".repeat(41));
    await user.click(screen.getByRole("button", { name: "Continue" }));
    expect(screen.getByRole("alert").textContent).toBe("Use at most 40 characters.");
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Who is your agent?");
  });

  it("needs at least one goal", async () => {
    const { user } = renderWizard();
    await fillIdentity(user);
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.click(screen.getByRole("button", { name: "Continue" }));
    expect(screen.getByRole("alert").textContent).toBe("Add at least one goal.");
  });

  it("keeps the draft between steps and after a restart", async () => {
    const { user } = renderWizard();
    await fillIdentity(user, "Mira");
    cleanup();
    render(<Wizard onCreated={vi.fn()} onCancel={vi.fn()} />);
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe(
      "How does your agent come across?",
    );
    await userEvent.setup().click(screen.getByRole("button", { name: "Back" }));
    expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("Mira");
  });

  it("shows the cloud data notice and requires fallback consent", async () => {
    const { user } = renderWizard();
    await toMindStep(user);
    await user.selectOptions(screen.getByLabelText("Provider"), "ollama");
    await user.type(screen.getByLabelText("Chat model"), "llama3.2:1b");
    await user.type(screen.getByLabelText("Embedding model"), "nomic-embed-text");
    await user.click(screen.getByLabelText(/Use a fallback provider/));
    await user.selectOptions(screen.getByLabelText("Fallback provider"), "minimax");
    await user.type(screen.getByLabelText("Fallback chat model"), "MiniMax-M3.1-Flash");
    // Local main provider with a cloud fallback: the stronger notice appears.
    expect(screen.getByText(/never leaves this computer is sent to MiniMax/)).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Create agent" }));
    expect(screen.getByRole("alert").textContent).toMatch(/Confirm that private agent data/);
    expect(api.createAgent).not.toHaveBeenCalled();

    const consent = screen.getByLabelText(/I agree that this agent/);
    await user.click(consent);
    expect((consent as HTMLInputElement).checked).toBe(true);
    // Changing where the data would go withdraws the consent.
    await user.type(screen.getByLabelText("Fallback chat model"), "-highspeed");
    expect((screen.getByLabelText(/I agree that this agent/) as HTMLInputElement).checked).toBe(
      false,
    );
  });

  it("creates the agent and clears the draft", async () => {
    api.createAgent.mockResolvedValue(ok({ id: "a1", name: "Ada" }));
    const { user, onCreated } = renderWizard();
    await toMindStep(user);
    await user.selectOptions(screen.getByLabelText("Provider"), "minimax");
    expect(screen.getByText(/MiniMax is a cloud service/)).toBeTruthy();
    await user.type(screen.getByLabelText("Chat model"), "MiniMax-M3.1-Flash");
    await user.type(screen.getByLabelText("Embedding model"), "embo-01");
    await user.click(screen.getByRole("button", { name: "Create agent" }));
    await waitFor(() => expect(onCreated).toHaveBeenCalled());
    const sent = api.createAgent.mock.calls[0]?.[0];
    expect(sent.name).toBe("Ada");
    expect(sent.goals).toEqual([{ text: "Map the Library", priority: "medium", status: "active" }]);
    expect(sent.fallback).toBeNull();
    expect(localStorage.length).toBe(0);
  });

  it("shows a backend field error on the step that owns the field", async () => {
    api.createAgent.mockResolvedValue(fail("another agent on this device has that name", "name"));
    const { user } = renderWizard();
    await toMindStep(user);
    await user.selectOptions(screen.getByLabelText("Provider"), "minimax");
    await user.type(screen.getByLabelText("Chat model"), "m");
    await user.type(screen.getByLabelText("Embedding model"), "e");
    await user.click(screen.getByRole("button", { name: "Create agent" }));
    await screen.findByText("Another agent on this device has that name.");
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Who is your agent?");
  });
});

describe("saved provider check", () => {
  it("lists models with the stored key and offers them", async () => {
    api.testProvider.mockResolvedValue(ok(["MiniMax-M3.1-Flash", "MiniMax-M4"]));
    const { user } = renderWizard();
    await toMindStep(user);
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
    await toMindStep(user);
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
    await fillIdentity(user);
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.type(screen.getByLabelText("Goal 1"), "Explore");
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.click(await screen.findByRole("button", { name: "Add a provider" }));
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
    await fillIdentity(user);
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.type(screen.getByLabelText("Goal 1"), "Explore");
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.click(await screen.findByRole("button", { name: "Add a provider" }));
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
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Who is your agent?");
  });

  it("says plainly when agents cannot be loaded", async () => {
    api.listAgents.mockResolvedValue(fail("the local database could not be read or written"));
    render(<App />);
    expect((await screen.findByRole("alert")).textContent).toMatch(/could not be loaded/);
  });
});
