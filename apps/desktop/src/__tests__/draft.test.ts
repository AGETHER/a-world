import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  clearDraft,
  emptyDraft,
  loadDraft,
  saveDraft,
  STEPS,
  toAgentDraft,
  validateStep,
} from "../lib/draft";

const V1_KEY = "aworld.wizard-draft.v1";
const V2_KEY = "aworld.wizard-draft.v2";

beforeEach(() => {
  localStorage.clear();
});
afterEach(() => {
  vi.restoreAllMocks();
});

describe("wizard steps", () => {
  it("starts at the mind and ends at the goals", () => {
    expect(STEPS).toEqual(["Mind", "Identity", "Look", "Personality", "Goals"]);
    expect(emptyDraft().step).toBe("Mind");
  });
});

describe("saved draft", () => {
  it("saves the step by name", () => {
    saveDraft({ ...emptyDraft(), step: "Goals" });
    expect(JSON.parse(localStorage.getItem(V2_KEY) ?? "null")?.step).toBe("Goals");
    expect(loadDraft().step).toBe("Goals");
  });

  it("moves a draft of the old step order to the new one", () => {
    localStorage.setItem(V1_KEY, JSON.stringify({ ...emptyDraft(), step: 2, name: "Mira" }));

    const loaded = loadDraft();
    expect(loaded.step).toBe("Goals");
    expect(loaded.name).toBe("Mira");
    // The migrated draft is written under the new key; the old one is removed.
    expect(localStorage.getItem(V1_KEY)).toBeNull();
    expect(JSON.parse(localStorage.getItem(V2_KEY) ?? "null")?.step).toBe("Goals");
  });

  it("maps every old index to its step", () => {
    const old = ["Identity", "Personality", "Goals", "Mind"];
    old.forEach((name, index) => {
      localStorage.clear();
      localStorage.setItem(V1_KEY, JSON.stringify({ ...emptyDraft(), step: index }));
      expect(loadDraft().step).toBe(name);
    });
  });

  it("keeps the migrated draft when the storage cannot be written", () => {
    localStorage.setItem(V1_KEY, JSON.stringify({ ...emptyDraft(), step: 3 }));
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("QuotaExceededError");
    });
    expect(loadDraft().step).toBe("Mind");
  });

  it("starts again when the saved draft is damaged", () => {
    localStorage.setItem(V2_KEY, "{not json");
    expect(loadDraft().step).toBe("Mind");
  });

  it("clears both the new and the old draft", () => {
    saveDraft(emptyDraft());
    localStorage.setItem(V1_KEY, "{}");
    clearDraft();
    expect(localStorage.length).toBe(0);
  });
});

describe("validation by step name", () => {
  it("checks the name on the identity step", () => {
    const draft = emptyDraft();
    expect(validateStep(draft, "Identity").name).toBe("Give your agent a name.");
    expect(validateStep({ ...draft, name: "Ada" }, "Identity")).toEqual({});
  });

  it("checks the goals on the goals step", () => {
    expect(validateStep(emptyDraft(), "Goals").goals).toBe("Add at least one goal.");
  });

  it("checks the mind on the mind step", () => {
    expect(validateStep(emptyDraft(), "Mind")["mind.provider"]).toBe(
      "Choose where this agent thinks.",
    );
  });

  it("asks nothing of the look step", () => {
    expect(validateStep(emptyDraft(), "Look")).toEqual({});
  });
});

describe("the agent draft", () => {
  it("never sends an avatar", () => {
    expect(toAgentDraft({ ...emptyDraft(), avatar: "#B45309" }).avatar).toBeNull();
    expect(toAgentDraft(emptyDraft()).avatar).toBeNull();
  });
});
