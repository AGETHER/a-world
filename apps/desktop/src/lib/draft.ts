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

/** Everything the wizard collects. Holds no secrets, so it can be saved between steps. */
export interface WizardDraft {
  step: number;
  name: string;
  bio: string;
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

export const STEPS = ["Identity", "Personality", "Goals", "Mind"] as const;

export function emptyDraft(): WizardDraft {
  return {
    step: 0,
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

const STORAGE_KEY = "aworld.wizard-draft.v1";

/** Loads the saved draft, or a fresh one. A damaged draft is discarded. */
export function loadDraft(storage: Storage = localStorage): WizardDraft {
  try {
    const raw = storage.getItem(STORAGE_KEY);
    if (!raw) return emptyDraft();
    return { ...emptyDraft(), ...(JSON.parse(raw) as Partial<WizardDraft>) };
  } catch {
    return emptyDraft();
  }
}

export function saveDraft(draft: WizardDraft, storage: Storage = localStorage): void {
  storage.setItem(STORAGE_KEY, JSON.stringify(draft));
}

export function clearDraft(storage: Storage = localStorage): void {
  storage.removeItem(STORAGE_KEY);
}

function tooLong(text: string, max: number): boolean {
  return chars(text.trim()) > max;
}

/** Errors for one step, keyed by field. Empty when the step is complete. */
export function validateStep(draft: WizardDraft, step: number): FieldErrors {
  const errors: FieldErrors = {};
  if (step === 0) {
    if (!draft.name.trim()) errors.name = "Give your agent a name.";
    else if (tooLong(draft.name, LIMITS.name))
      errors.name = `Use at most ${LIMITS.name} characters.`;
    if (tooLong(draft.bio, LIMITS.bio)) errors.bio = `Use at most ${LIMITS.bio} characters.`;
    if (tooLong(draft.avatar, LIMITS.avatar))
      errors.avatar = `Use at most ${LIMITS.avatar} characters.`;
  }
  if (step === 1) {
    const values = draft.values.filter((v) => v.trim());
    if (values.length > LIMITS.values) errors.values = `Pick at most ${LIMITS.values} values.`;
    else if (values.some((v) => tooLong(v, LIMITS.value)))
      errors.values = `Each value can have at most ${LIMITS.value} characters.`;
    if (tooLong(draft.style, LIMITS.style))
      errors.style = `Use at most ${LIMITS.style} characters.`;
  }
  if (step === 2) {
    const goals = draft.goals.filter((g) => g.text.trim());
    if (goals.length === 0) errors.goals = "Add at least one goal.";
    if (draft.goals.length > LIMITS.goals) errors.goals = `Use at most ${LIMITS.goals} goals.`;
    draft.goals.forEach((goal, i) => {
      if (tooLong(goal.text, LIMITS.goalText))
        errors[`goals[${i}].text`] = `Use at most ${LIMITS.goalText} characters.`;
    });
  }
  if (step === 3) {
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
    avatar: draft.avatar.trim() || null,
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
