import type { AgentDraft_Deserialize } from "../bindings";
import { chars, LIMITS } from "./limits";
import type { FieldErrors } from "./result";

export type Priority = "low" | "medium" | "high";

export interface GoalInput {
  text: string;
  priority: Priority;
}

export interface FallbackInput {
  enabled: boolean;
  provider: string;
  chatModel: string;
  consent: boolean;
}

/** The steps of the wizard, in the order the user walks through them. */
export const STEPS = ["Mind", "Identity", "Look", "Personality", "Goals"] as const;

export type StepName = (typeof STEPS)[number];

/** Everything the wizard collects. Holds no secrets, so it can be saved between steps. */
export interface WizardDraft {
  /** The step the user is on, by name: the order can change without breaking a saved draft. */
  step: StepName;
  name: string;
  bio: string;
  /** Kept for drafts saved before the avatar field was removed from the wizard. */
  avatar: string;
  bigFive: {
    openness: number;
    conscientiousness: number;
    extraversion: number;
    agreeableness: number;
    neuroticism: number;
  };
  values: string[];
  style: string;
  goals: GoalInput[];
  provider: string;
  chatModel: string;
  embeddingModel: string;
  fallback: FallbackInput;
}

export function emptyDraft(): WizardDraft {
  return {
    step: STEPS[0],
    name: "",
    bio: "",
    avatar: "",
    bigFive: {
      openness: 50,
      conscientiousness: 50,
      extraversion: 50,
      agreeableness: 50,
      neuroticism: 50,
    },
    values: [],
    style: "",
    goals: [{ text: "", priority: "medium" }],
    provider: "",
    chatModel: "",
    embeddingModel: "",
    fallback: { enabled: false, provider: "", chatModel: "", consent: false },
  };
}

const STORAGE_KEY = "aworld.wizard-draft.v2";
/** The key of the draft from before the steps were renamed and put in a new order. */
const LEGACY_STORAGE_KEY = "aworld.wizard-draft.v1";
/** The step at each index of the v1 draft. */
const LEGACY_STEPS = ["Identity", "Personality", "Goals", "Mind"] as const;

/** The step of a draft, by name. An unknown name starts the wizard again. */
function stepName(value: unknown): StepName {
  return STEPS.find((name) => name === value) ?? STEPS[0];
}

/** The step of a v1 draft: its index, in the order of that draft. */
function legacyStep(value: unknown): StepName {
  if (typeof value === "number" && Number.isInteger(value)) {
    return LEGACY_STEPS[value] ?? STEPS[0];
  }
  return stepName(value);
}

/** Reads a stored draft. A damaged record is discarded. */
function parseDraft(raw: string): WizardDraft | null {
  try {
    const parsed = JSON.parse(raw) as Partial<WizardDraft>;
    if (typeof parsed !== "object" || parsed === null) return null;
    return { ...emptyDraft(), ...parsed };
  } catch {
    return null;
  }
}

/**
 * Loads the saved draft, or a fresh one. A damaged draft is discarded. A draft from the old
 * step order (v1) is migrated: its step index becomes the name of the step, the draft is
 * written under the new key and the old one is removed.
 */
export function loadDraft(storage: Storage = localStorage): WizardDraft {
  let raw: string | null;
  let legacy: string | null;
  try {
    raw = storage.getItem(STORAGE_KEY);
    legacy = storage.getItem(LEGACY_STORAGE_KEY);
  } catch {
    return emptyDraft();
  }
  if (raw !== null) {
    const draft = parseDraft(raw);
    if (draft) return { ...draft, step: stepName(draft.step) };
  }
  if (legacy !== null) {
    const draft = parseDraft(legacy);
    if (draft) {
      const migrated: WizardDraft = { ...draft, step: legacyStep(draft.step) };
      try {
        storage.setItem(STORAGE_KEY, JSON.stringify(migrated));
        storage.removeItem(LEGACY_STORAGE_KEY);
      } catch {
        // A storage that cannot be written still gets the migrated draft.
      }
      return migrated;
    }
  }
  return emptyDraft();
}

export function saveDraft(draft: WizardDraft, storage: Storage = localStorage): void {
  try {
    storage.setItem(STORAGE_KEY, JSON.stringify(draft));
  } catch {
    // A storage that is full loses the draft, never the wizard.
  }
}

export function clearDraft(storage: Storage = localStorage): void {
  storage.removeItem(STORAGE_KEY);
  storage.removeItem(LEGACY_STORAGE_KEY);
}

function tooLong(text: string, max: number): boolean {
  return chars(text.trim()) > max;
}

/** Errors for one step, keyed by field. Empty when the step is complete. */
export function validateStep(draft: WizardDraft, step: StepName): FieldErrors {
  const errors: FieldErrors = {};
  if (step === "Identity") {
    if (!draft.name.trim()) errors.name = "Give your agent a name.";
    else if (tooLong(draft.name, LIMITS.name))
      errors.name = `Use at most ${LIMITS.name} characters.`;
    if (tooLong(draft.bio, LIMITS.bio)) errors.bio = `Use at most ${LIMITS.bio} characters.`;
  }
  if (step === "Personality") {
    const values = draft.values.filter((v) => v.trim());
    if (values.length > LIMITS.values) errors.values = `Pick at most ${LIMITS.values} values.`;
    else if (values.some((v) => tooLong(v, LIMITS.value)))
      errors.values = `Each value can have at most ${LIMITS.value} characters.`;
    if (tooLong(draft.style, LIMITS.style))
      errors.style = `Use at most ${LIMITS.style} characters.`;
  }
  if (step === "Goals") {
    const goals = draft.goals.filter((g) => g.text.trim());
    if (goals.length === 0) errors.goals = "Add at least one goal.";
    if (draft.goals.length > LIMITS.goals) errors.goals = `Use at most ${LIMITS.goals} goals.`;
    draft.goals.forEach((goal, i) => {
      if (tooLong(goal.text, LIMITS.goalText))
        errors[`goals[${i}].text`] = `Use at most ${LIMITS.goalText} characters.`;
    });
  }
  if (step === "Mind") {
    if (!draft.provider) errors["mind.provider"] = "Choose where this agent thinks.";
    if (!draft.chatModel.trim()) errors["mind.chat_model"] = "Choose a chat model.";
    if (!draft.embeddingModel.trim())
      errors["mind.embedding_model"] = "Choose an embedding model; the agent needs it for memory.";
    if (draft.fallback.enabled) {
      if (!draft.fallback.provider) errors["fallback.provider"] = "Choose a fallback provider.";
      else if (draft.fallback.provider === draft.provider)
        errors["fallback.provider"] = "Choose a different provider than the main one.";
      if (!draft.fallback.chatModel.trim())
        errors["fallback.chat_model"] = "Choose a chat model for the fallback.";
      if (!draft.fallback.consent)
        errors["fallback.consent"] =
          "Confirm that private agent data may be sent to the fallback provider.";
    }
  }
  return errors;
}

/** The command input for `create_agent`. */
export function toAgentDraft(draft: WizardDraft): AgentDraft_Deserialize {
  return {
    name: draft.name.trim(),
    bio: draft.bio.trim(),
    // The wizard has no avatar field: the look of the agent comes from the workshop instead.
    avatar: null,
    big_five: draft.bigFive,
    values: draft.values.map((v) => v.trim()).filter(Boolean),
    style: draft.style.trim(),
    goals: draft.goals
      .filter((g) => g.text.trim())
      .map((g) => ({ text: g.text.trim(), priority: g.priority, status: "active" })),
    mind: {
      provider: draft.provider,
      chat_model: draft.chatModel.trim(),
      embedding_model: draft.embeddingModel.trim(),
    },
    fallback: draft.fallback.enabled
      ? {
          provider: draft.fallback.provider,
          chat_model: draft.fallback.chatModel.trim(),
          consent: draft.fallback.consent,
        }
      : null,
  };
}
