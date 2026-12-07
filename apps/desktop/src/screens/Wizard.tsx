import { useEffect, useRef, useState } from "react";

import { commands, type AgentSummary } from "../api";
import type { ProviderView_Serialize } from "../bindings";
import { Field, inputClass, PrimaryButton, QuietButton } from "../components/Field";
import { ProviderForm } from "../components/ProviderForm";
import {
  clearDraft,
  loadDraft,
  saveDraft,
  STEPS,
  toAgentDraft,
  validateStep,
  type Priority,
  type WizardDraft,
} from "../lib/draft";
import { LIMITS } from "../lib/limits";
import { describe, wizardField, type FieldErrors } from "../lib/result";

const TRAITS: { key: keyof WizardDraft["bigFive"]; label: string; low: string; high: string }[] = [
  { key: "openness", label: "Openness", low: "prefers the familiar", high: "seeks new ideas" },
  {
    key: "conscientiousness",
    label: "Conscientiousness",
    low: "spontaneous",
    high: "organised and careful",
  },
  { key: "extraversion", label: "Extraversion", low: "reserved", high: "outgoing" },
  { key: "agreeableness", label: "Agreeableness", low: "blunt", high: "warm and accommodating" },
  { key: "neuroticism", label: "Neuroticism", low: "even-tempered", high: "easily unsettled" },
];

const HEADLINES = [
  "Who is your agent?",
  "How does your agent come across?",
  "What does your agent want?",
  "Where does your agent think?",
];

interface WizardProps {
  onCreated: (agent: AgentSummary) => void;
  onCancel: () => void;
}

export function Wizard({ onCreated, onCancel }: WizardProps) {
  const [draft, setDraft] = useState<WizardDraft>(() => loadDraft());
  const [errors, setErrors] = useState<FieldErrors>({});
  const [providers, setProviders] = useState<ProviderView_Serialize[]>([]);
  const [models, setModels] = useState<Record<string, string[]>>({});
  const [addingProvider, setAddingProvider] = useState(false);
  const [busy, setBusy] = useState(false);
  const [formError, setFormError] = useState("");
  const [checking, setChecking] = useState<string | null>(null);
  const [checkStatus, setCheckStatus] = useState<{ ok: boolean; text: string } | null>(null);
  const headline = useRef<HTMLHeadingElement>(null);

  useEffect(() => saveDraft(draft), [draft]);
  useEffect(() => {
    void commands.listProviders().then((r) => {
      if (r.status === "ok") setProviders(r.data);
    });
  }, []);
  useEffect(() => {
    headline.current?.focus();
    headline.current?.scrollIntoView?.({ block: "start" });
  }, [draft.step]);

  const update = (patch: Partial<WizardDraft>) => setDraft((d) => ({ ...d, ...patch }));
  const step = draft.step;
  const primary = providers.find((p) => p.profile.id === draft.provider);
  const fallbackView = providers.find((p) => p.profile.id === draft.fallback.provider);

  function next() {
    const found = validateStep(draft, step);
    setErrors(found);
    if (Object.keys(found).length === 0) update({ step: step + 1 });
  }

  async function create() {
    const found = validateStep(draft, 3);
    setErrors(found);
    if (Object.keys(found).length > 0) return;
    setBusy(true);
    setFormError("");
    const result = await commands.createAgent(toAgentDraft(draft));
    setBusy(false);
    if (result.status === "ok") {
      clearDraft();
      onCreated(result.data);
      return;
    }
    const field = result.error.field ? wizardField(result.error.field) : null;
    if (field) {
      setErrors({ [field]: describe(result.error) });
      const owner = ["name", "bio", "avatar"].some((f) => field.startsWith(f))
        ? 0
        : field.startsWith("values") || field.startsWith("style") || field.startsWith("big_five")
          ? 1
          : field.startsWith("goals")
            ? 2
            : 3;
      update({ step: owner });
    } else {
      setFormError(describe(result.error));
    }
  }

  /** Lists the models of a saved provider, using its stored key. */
  async function checkProvider(id: string) {
    const view = providers.find((p) => p.profile.id === id);
    if (!view) return;
    setChecking(id);
    setCheckStatus(null);
    const p = view.profile;
    const result = await commands.testProvider(
      {
        id: p.id,
        label: p.label,
        kind: p.kind,
        base_url: p.base_url,
        embedding_provider: p.embedding_provider ?? null,
      },
      null,
      draft.chatModel || null,
    );
    setChecking(null);
    if (result.status === "ok") {
      setModels((m) => ({ ...m, [id]: result.data }));
      setCheckStatus({
        ok: true,
        text: `${p.label} answered. ${result.data.length} models to choose from.`,
      });
    } else {
      setCheckStatus({ ok: false, text: describe(result.error) });
    }
  }

  function setFallback(patch: Partial<WizardDraft["fallback"]>) {
    // Any change to where private data would go withdraws the earlier consent.
    const changesDestination = "provider" in patch || "chatModel" in patch;
    setDraft((d) => ({
      ...d,
      fallback: {
        ...d.fallback,
        ...patch,
        consent: changesDestination ? false : (patch.consent ?? d.fallback.consent),
      },
    }));
  }

  return (
    <article className="mx-auto max-w-[42rem] px-8 py-10">
      <ol className="flex flex-wrap gap-x-6 gap-y-1 text-sm text-muted" aria-label="Steps">
        {STEPS.map((name, i) => (
          <li
            key={name}
            aria-current={i === step ? "step" : undefined}
            className={i === step ? "font-medium text-accent" : ""}
          >
            {i + 1}. {name}
          </li>
        ))}
      </ol>
      <h1 ref={headline} tabIndex={-1} className="mt-6 text-3xl">
        {HEADLINES[step]}
      </h1>

      <div className="mt-8 flex flex-col gap-7">
        {step === 0 && (
          <>
            <Field
              label="Name"
              help="Unique on this computer."
              error={errors.name}
              count={{ value: draft.name, max: LIMITS.name }}
            >
              {({ id, describedBy, invalid }) => (
                <input
                  id={id}
                  className={inputClass}
                  value={draft.name}
                  aria-invalid={invalid}
                  aria-describedby={describedBy}
                  onChange={(e) => update({ name: e.target.value })}
                />
              )}
            </Field>
            <Field
              label="Short bio"
              help="How others see your agent at first."
              error={errors.bio}
              count={{ value: draft.bio, max: LIMITS.bio }}
            >
              {({ id, describedBy, invalid }) => (
                <textarea
                  id={id}
                  rows={4}
                  className={inputClass}
                  value={draft.bio}
                  aria-invalid={invalid}
                  aria-describedby={describedBy}
                  onChange={(e) => update({ bio: e.target.value })}
                />
              )}
            </Field>
            <Field
              label="Avatar"
              help="Optional: an emoji or a color such as #B45309."
              error={errors.avatar}
            >
              {({ id, describedBy, invalid }) => (
                <input
                  id={id}
                  className={`${inputClass} max-w-40`}
                  value={draft.avatar}
                  aria-invalid={invalid}
                  aria-describedby={describedBy}
                  onChange={(e) => update({ avatar: e.target.value })}
                />
              )}
            </Field>
          </>
        )}

        {step === 1 && (
          <>
            <fieldset className="flex flex-col gap-5">
              <legend className="font-medium">Personality</legend>
              <p className="text-sm text-muted">
                Simulated traits that shape how the agent speaks and decides, from 0 to 100.
              </p>
              {TRAITS.map((t) => (
                <div key={t.key} className="flex flex-col gap-1">
                  <label htmlFor={`trait-${t.key}`} className="flex justify-between">
                    <span>{t.label}</span>
                    <span className="tabular-nums text-muted">{draft.bigFive[t.key]}</span>
                  </label>
                  <input
                    id={`trait-${t.key}`}
                    type="range"
                    min={0}
                    max={100}
                    value={draft.bigFive[t.key]}
                    className="accent-accent"
                    aria-valuetext={`${draft.bigFive[t.key]}: from ${t.low} to ${t.high}`}
                    onChange={(e) =>
                      update({ bigFive: { ...draft.bigFive, [t.key]: Number(e.target.value) } })
                    }
                  />
                  <div className="flex justify-between text-sm text-muted">
                    <span>{t.low}</span>
                    <span>{t.high}</span>
                  </div>
                </div>
              ))}
            </fieldset>
            <Field
              label="Values"
              help={`Up to ${LIMITS.values}, separated by commas.`}
              error={errors.values}
            >
              {({ id, describedBy, invalid }) => (
                <input
                  id={id}
                  className={inputClass}
                  value={draft.values.join(", ")}
                  aria-invalid={invalid}
                  aria-describedby={describedBy}
                  onChange={(e) =>
                    update({ values: e.target.value.split(",").map((v) => v.trimStart()) })
                  }
                />
              )}
            </Field>
            <Field
              label="Speaking style"
              help="For example: short sentences, dry humour."
              error={errors.style}
              count={{ value: draft.style, max: LIMITS.style }}
            >
              {({ id, describedBy, invalid }) => (
                <textarea
                  id={id}
                  rows={2}
                  className={inputClass}
                  value={draft.style}
                  aria-invalid={invalid}
                  aria-describedby={describedBy}
                  onChange={(e) => update({ style: e.target.value })}
                />
              )}
            </Field>
          </>
        )}

        {step === 2 && (
          <fieldset className="flex flex-col gap-5">
            <legend className="sr-only">Goals</legend>
            <p className="text-muted">
              One to three goals your agent pursues on its own. You can change them later.
            </p>
            {errors.goals && (
              <p role="alert" className="text-danger">
                {errors.goals}
              </p>
            )}
            {draft.goals.map((goal, i) => (
              <div key={i} className="flex flex-col gap-3 border-t border-rule pt-4">
                <Field
                  label={`Goal ${i + 1}`}
                  error={errors[`goals[${i}].text`]}
                  count={{ value: goal.text, max: LIMITS.goalText }}
                >
                  {({ id, describedBy, invalid }) => (
                    <textarea
                      id={id}
                      rows={2}
                      className={inputClass}
                      value={goal.text}
                      aria-invalid={invalid}
                      aria-describedby={describedBy}
                      onChange={(e) =>
                        update({
                          goals: draft.goals.map((g, j) =>
                            j === i ? { ...g, text: e.target.value } : g,
                          ),
                        })
                      }
                    />
                  )}
                </Field>
                <div className="flex items-end justify-between gap-4">
                  <Field label="Priority" error={errors[`goals[${i}].priority`]}>
                    {({ id }) => (
                      <select
                        id={id}
                        className={inputClass}
                        value={goal.priority}
                        onChange={(e) =>
                          update({
                            goals: draft.goals.map((g, j) =>
                              j === i ? { ...g, priority: e.target.value as Priority } : g,
                            ),
                          })
                        }
                      >
                        <option value="low">Low</option>
                        <option value="medium">Medium</option>
                        <option value="high">High</option>
                      </select>
                    )}
                  </Field>
                  {draft.goals.length > 1 && (
                    <QuietButton
                      onClick={() => update({ goals: draft.goals.filter((_, j) => j !== i) })}
                    >
                      Remove goal {i + 1}
                    </QuietButton>
                  )}
                </div>
              </div>
            ))}
            {draft.goals.length < LIMITS.goals && (
              <div className="-ml-3">
                <QuietButton
                  onClick={() =>
                    update({ goals: [...draft.goals, { text: "", priority: "medium" }] })
                  }
                >
                  Add a goal
                </QuietButton>
              </div>
            )}
          </fieldset>
        )}

        {step === 3 && (
          <>
            {providers.length === 0 && !addingProvider && (
              <p>
                No provider yet. Add one to choose where this agent thinks: a model on this
                computer, or a cloud service with an API key.
              </p>
            )}
            {providers.length > 0 && (
              <Field label="Provider" error={errors["mind.provider"]}>
                {({ id, invalid }) => (
                  <select
                    id={id}
                    className={inputClass}
                    value={draft.provider}
                    aria-invalid={invalid}
                    onChange={(e) => update({ provider: e.target.value })}
                  >
                    <option value="">Choose…</option>
                    {providers.map((p) => (
                      <option key={p.profile.id} value={p.profile.id}>
                        {p.profile.label} {p.local ? "(on this computer)" : "(cloud)"}
                      </option>
                    ))}
                  </select>
                )}
              </Field>
            )}
            {primary && (
              <div className="flex flex-wrap items-center gap-3">
                <div className="-ml-3">
                  <QuietButton
                    onClick={() => void checkProvider(primary.profile.id)}
                    disabled={checking !== null}
                  >
                    {checking === primary.profile.id
                      ? "Checking…"
                      : "Check connection and list models"}
                  </QuietButton>
                </div>
                {checkStatus && (
                  <p
                    role={checkStatus.ok ? "status" : "alert"}
                    className={checkStatus.ok ? "text-muted" : "text-danger"}
                  >
                    {checkStatus.text}
                  </p>
                )}
              </div>
            )}
            {addingProvider ? (
              <ProviderForm
                saved={providers}
                onCancel={() => setAddingProvider(false)}
                onSaved={(view, found) => {
                  setProviders((list) => [
                    ...list.filter((p) => p.profile.id !== view.profile.id),
                    view,
                  ]);
                  setModels((m) => ({ ...m, [view.profile.id]: found }));
                  update({ provider: view.profile.id });
                  setAddingProvider(false);
                }}
              />
            ) : (
              <div className="-ml-3">
                <QuietButton onClick={() => setAddingProvider(true)}>
                  {providers.length > 0 ? "Add another provider" : "Add a provider"}
                </QuietButton>
              </div>
            )}
            {primary && !primary.local && (
              <p className="border-l-2 border-accent pl-3">
                {primary.profile.label} is a cloud service. It receives this agent&apos;s private
                data in every prompt: its personality, goals and recalled memories.
              </p>
            )}
            <ModelField
              label="Chat model"
              value={draft.chatModel}
              options={models[draft.provider]}
              error={errors["mind.chat_model"]}
              onChange={(chatModel) => update({ chatModel })}
            />
            <ModelField
              label="Embedding model"
              help="Used to store and recall memories."
              value={draft.embeddingModel}
              options={models[primary?.profile.embedding_provider ?? draft.provider]}
              error={errors["mind.embedding_model"]}
              onChange={(embeddingModel) => update({ embeddingModel })}
            />

            <fieldset className="flex flex-col gap-4 border-t border-rule pt-6">
              <legend className="sr-only">Fallback provider</legend>
              <label className="flex items-start gap-3">
                <input
                  type="checkbox"
                  className="mt-1.5 accent-accent"
                  checked={draft.fallback.enabled}
                  onChange={(e) => setFallback({ enabled: e.target.checked, consent: false })}
                />
                <span>
                  Use a fallback provider when the main one fails
                  <span className="block text-sm text-muted">
                    Optional. Chat only; memory embeddings never fall back.
                  </span>
                </span>
              </label>
              {draft.fallback.enabled && (
                <>
                  <Field label="Fallback provider" error={errors["fallback.provider"]}>
                    {({ id, invalid }) => (
                      <select
                        id={id}
                        className={inputClass}
                        value={draft.fallback.provider}
                        aria-invalid={invalid}
                        onChange={(e) => setFallback({ provider: e.target.value })}
                      >
                        <option value="">Choose…</option>
                        {providers
                          .filter((p) => p.profile.id !== draft.provider)
                          .map((p) => (
                            <option key={p.profile.id} value={p.profile.id}>
                              {p.profile.label} {p.local ? "(on this computer)" : "(cloud)"}
                            </option>
                          ))}
                      </select>
                    )}
                  </Field>
                  <ModelField
                    label="Fallback chat model"
                    value={draft.fallback.chatModel}
                    options={models[draft.fallback.provider]}
                    error={errors["fallback.chat_model"]}
                    onChange={(chatModel) => setFallback({ chatModel })}
                  />
                  {fallbackView && !fallbackView.local && primary?.local && (
                    <p className="border-l-2 border-danger pl-3">
                      Your main provider runs on this computer, but the fallback is a cloud service.
                      When the fallback is used, private data that otherwise never leaves this
                      computer is sent to {fallbackView.profile.label}.
                    </p>
                  )}
                  <label className="flex items-start gap-3">
                    <input
                      type="checkbox"
                      className="mt-1.5 accent-accent"
                      checked={draft.fallback.consent}
                      aria-invalid={Boolean(errors["fallback.consent"])}
                      onChange={(e) => setFallback({ consent: e.target.checked })}
                    />
                    <span>
                      I agree that this agent&apos;s private data (personality, goals and recalled
                      memories) may be sent to{" "}
                      {fallbackView?.profile.label ?? "the fallback provider"} when the main
                      provider fails.
                    </span>
                  </label>
                  {errors["fallback.consent"] && (
                    <p role="alert" className="text-danger">
                      {errors["fallback.consent"]}
                    </p>
                  )}
                </>
              )}
            </fieldset>
          </>
        )}
      </div>

      {formError && (
        <p role="alert" className="mt-6 text-danger">
          {formError}
        </p>
      )}
      <div className="mt-10 flex items-center justify-between border-t border-rule pt-6">
        <div className="-ml-3 flex gap-2">
          {step > 0 && <QuietButton onClick={() => update({ step: step - 1 })}>Back</QuietButton>}
          <QuietButton onClick={onCancel}>Close</QuietButton>
        </div>
        {step < 3 ? (
          <PrimaryButton onClick={next}>Continue</PrimaryButton>
        ) : (
          <PrimaryButton onClick={() => void create()} disabled={busy}>
            {busy ? "Creating…" : "Create agent"}
          </PrimaryButton>
        )}
      </div>
      <p className="mt-4 text-sm text-muted">
        Your answers are kept on this computer until you create the agent.
      </p>
    </article>
  );
}

interface ModelFieldProps {
  label: string;
  help?: string;
  value: string;
  options: string[] | undefined;
  error: string | undefined;
  onChange: (value: string) => void;
}

/** A model ID: pick from the tested provider's list, or type one. */
function ModelField({ label, help, value, options, error, onChange }: ModelFieldProps) {
  const listId = `${label.replace(/\s+/g, "-").toLowerCase()}-options`;
  return (
    <Field
      label={label}
      help={
        help ??
        (options?.length ? undefined : "Type the model ID exactly as the provider names it.")
      }
      error={error}
    >
      {({ id, describedBy, invalid }) => (
        <>
          <input
            id={id}
            list={options?.length ? listId : undefined}
            className={inputClass}
            value={value}
            spellCheck={false}
            aria-invalid={invalid}
            aria-describedby={describedBy}
            onChange={(e) => onChange(e.target.value)}
          />
          {options && options.length > 0 && (
            <datalist id={listId}>
              {options.map((m) => (
                <option key={m} value={m} />
              ))}
            </datalist>
          )}
        </>
      )}
    </Field>
  );
}
