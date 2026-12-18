import { useState } from "react";

import { commands } from "../../api";
import type { AgentDetail, BigFiveDto } from "../../bindings";
import { Field, inputClass, PrimaryButton, QuietButton } from "../../components/Field";
import {
  emptyDraft,
  toAgentDraft,
  validateStep,
  type Priority,
  type WizardDraft,
} from "../../lib/draft";
import { chars, LIMITS } from "../../lib/limits";
import { describe, wizardField, type FieldErrors } from "../../lib/result";
import { Metadata, request, Timestamp } from "./shared";

const traits: [keyof BigFiveDto, string][] = [
  ["openness", "Openness"],
  ["conscientiousness", "Conscientiousness"],
  ["extraversion", "Extraversion"],
  ["agreeableness", "Agreeableness"],
  ["neuroticism", "Neuroticism"],
];
const priorities = ["low", "medium", "high"] as const;

interface ProfileProps {
  agent: AgentDetail;
  onEdit: () => void;
  onSaved: (agent: AgentDetail) => void;
  onConflict: () => void;
}

export function ProfileDetails({ agent, onEdit, onSaved, onConflict }: ProfileProps) {
  const [editing, setEditing] = useState(false);
  const [saved, setSaved] = useState(false);
  return (
    <div className="space-y-5">
      <Metadata
        items={[
          ["Public key", <code>{agent.summary.public_key}</code>],
          ["Born", <Timestamp value={agent.summary.born_at} />],
          ["Soul version", agent.soul_version],
        ]}
      />
      {editing ? (
        <ProfileForm
          agent={agent}
          onCancel={() => setEditing(false)}
          onConflict={onConflict}
          onSaved={(updated) => {
            onSaved(updated);
            setEditing(false);
            setSaved(true);
          }}
        />
      ) : (
        <>
          <Metadata
            items={[
              ["Short bio", agent.summary.bio || "None"],
              ["Avatar", agent.summary.avatar || "None"],
              ["Values", agent.values.length ? agent.values.join(", ") : "None"],
              ["Speaking style", agent.style || "None"],
            ]}
          />
          <h2 className="text-xl">Big Five (simulated traits)</h2>
          <Metadata items={traits.map(([key, label]) => [label, `${agent.big_five[key]} / 100`])} />
          <h2 className="text-xl">Goals</h2>
          <ul className="list-disc space-y-1 pl-5">
            {agent.goals.map((goal, index) => (
              <li key={index} className="whitespace-pre-wrap wrap-anywhere">
                {goal.text}{" "}
                <span className="text-sm text-muted">
                  ({goal.priority}, {goal.status})
                </span>
              </li>
            ))}
          </ul>
          {agent.sub_goals.length > 0 && (
            <>
              <h3 className="text-lg">Sub-goals the agent set</h3>
              <ul className="list-disc space-y-1 pl-5">
                {agent.sub_goals.map((goal, index) => (
                  <li key={index} className="whitespace-pre-wrap wrap-anywhere">
                    {goal.text}{" "}
                    <span className="text-sm text-muted">
                      ({goal.priority}, {goal.status})
                    </span>
                  </li>
                ))}
              </ul>
            </>
          )}
          {saved && <p role="status">Profile saved.</p>}
          {agent.summary.state !== "retired" && (
            <PrimaryButton
              onClick={() => {
                onEdit();
                setSaved(false);
                setEditing(true);
              }}
            >
              Edit profile
            </PrimaryButton>
          )}
        </>
      )}
    </div>
  );
}

function ProfileForm({
  agent,
  onSaved,
  onConflict,
  onCancel,
}: Omit<ProfileProps, "onEdit"> & { onCancel: () => void }) {
  const [draft, setDraft] = useState<WizardDraft>(() => ({
    ...emptyDraft(),
    ...agent.summary,
    avatar: agent.summary.avatar ?? "",
    bigFive: agent.big_five,
    values: agent.values,
    style: agent.style,
    goals: agent.goals.map(({ text, priority }) => ({ text, priority: priority as Priority })),
  }));
  const [errors, setErrors] = useState<FieldErrors>({});
  const [formError, setFormError] = useState("");
  const [busy, setBusy] = useState(false);
  const update = (patch: Partial<WizardDraft>) => setDraft((value) => ({ ...value, ...patch }));

  async function save() {
    const found = {
      ...validateStep(draft, "Identity"),
      ...validateStep(draft, "Personality"),
      ...validateStep(draft, "Goals"),
    };
    delete found.name;
    if (chars(draft.avatar.trim()) > LIMITS.avatar)
      found.avatar = `Use at most ${LIMITS.avatar} characters.`;
    setErrors(found);
    setFormError("");
    if (busy || Object.keys(found).length) return;
    const { bio, big_five, values, style, goals } = toAgentDraft(draft);
    setBusy(true);
    const result = await request(
      commands.updateAgent(agent.summary.id, {
        expected_soul_version: agent.soul_version,
        bio,
        avatar: draft.avatar.trim() || null,
        big_five,
        values,
        style,
        goals,
      }),
    );
    setBusy(false);
    if (result.status === "ok") onSaved(result.data);
    else if (result.error.code === "conflict") onConflict();
    else {
      if (result.error.field)
        setErrors({ [wizardField(result.error.field)]: describe(result.error) });
      setFormError(describe(result.error));
    }
  }

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <fieldset disabled={busy} className="flex flex-col gap-5">
        <legend className="mb-4 font-medium">Edit profile</legend>
        {(
          [
            ["bio", "Short bio", LIMITS.bio, 4],
            ["avatar", "Avatar", LIMITS.avatar, 0],
            ["style", "Speaking style", LIMITS.style, 2],
          ] as const
        ).map(([key, label, max, rows]) => (
          <Field
            key={key}
            label={label}
            count={{ value: draft[key], max }}
            error={errors[key]}
            help={
              key === "avatar" ? "Optional. Use an emoji or a color such as #B45309." : undefined
            }
          >
            {({ id, describedBy, invalid }) => {
              const props = {
                id,
                className: inputClass,
                value: draft[key],
                "aria-invalid": invalid,
                "aria-describedby": describedBy,
                onChange: (event: React.ChangeEvent<HTMLInputElement | HTMLTextAreaElement>) =>
                  update({ [key]: event.target.value }),
              };
              return rows ? <textarea rows={rows} {...props} /> : <input {...props} />;
            }}
          </Field>
        ))}
        <fieldset className="space-y-2">
          <legend className="mb-2 font-medium">Big Five (simulated traits)</legend>
          {traits.map(([key, label]) => (
            <Field key={key} label={label} error={errors[`big_five.${key}`]}>
              {({ id, describedBy, invalid }) => (
                <div className="flex items-center gap-3">
                  <input
                    id={id}
                    type="range"
                    min={0}
                    max={100}
                    className="w-full accent-accent"
                    value={draft.bigFive[key]}
                    aria-invalid={invalid}
                    aria-describedby={describedBy}
                    onChange={(event) =>
                      update({ bigFive: { ...draft.bigFive, [key]: Number(event.target.value) } })
                    }
                  />
                  <span className="w-8 text-right text-sm tabular-nums" aria-hidden="true">
                    {draft.bigFive[key]}
                  </span>
                </div>
              )}
            </Field>
          ))}
        </fieldset>
        <fieldset className="space-y-2">
          <legend className="mb-2 font-medium">Values</legend>
          {errors.values && (
            <p role="alert" className="text-danger">
              {errors.values}
            </p>
          )}
          {draft.values.map((value, index) => (
            <div key={index} className="flex items-start gap-2">
              <div className="min-w-0 flex-1">
                <Field label={`Value ${index + 1}`} error={errors[`values[${index}]`]}>
                  {({ id, describedBy, invalid }) => (
                    <input
                      id={id}
                      className={inputClass}
                      value={value}
                      aria-invalid={invalid}
                      aria-describedby={describedBy}
                      onChange={(event) =>
                        update({
                          values: draft.values.map((item, i) =>
                            i === index ? event.target.value : item,
                          ),
                        })
                      }
                    />
                  )}
                </Field>
              </div>
              <QuietButton
                aria-label={`Remove value ${index + 1}`}
                onClick={() => update({ values: draft.values.filter((_, i) => i !== index) })}
              >
                Remove
              </QuietButton>
            </div>
          ))}
          <QuietButton
            disabled={draft.values.length >= LIMITS.values}
            onClick={() => update({ values: [...draft.values, ""] })}
          >
            Add value
          </QuietButton>
        </fieldset>
        <fieldset className="space-y-3">
          <legend className="mb-2 font-medium">Goals</legend>
          {errors.goals && (
            <p role="alert" className="text-danger">
              {errors.goals}
            </p>
          )}
          {draft.goals.map((goal, index) => (
            <div key={index} className="space-y-2 border-t border-rule pt-3">
              <Field
                label={`Goal ${index + 1}`}
                error={errors[`goals[${index}].text`]}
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
                    onChange={(event) =>
                      update({
                        goals: draft.goals.map((item, i) =>
                          i === index ? { ...item, text: event.target.value } : item,
                        ),
                      })
                    }
                  />
                )}
              </Field>
              <Field
                label={`Goal ${index + 1} priority`}
                error={errors[`goals[${index}].priority`]}
              >
                {({ id, describedBy, invalid }) => (
                  <select
                    id={id}
                    className={`${inputClass} max-w-40`}
                    value={goal.priority}
                    aria-invalid={invalid}
                    aria-describedby={describedBy}
                    onChange={(event) =>
                      update({
                        goals: draft.goals.map((item, i) =>
                          i === index
                            ? { ...item, priority: event.target.value as Priority }
                            : item,
                        ),
                      })
                    }
                  >
                    {priorities.map((priority) => (
                      <option key={priority} value={priority}>
                        {priority[0]?.toUpperCase()}
                        {priority.slice(1)}
                      </option>
                    ))}
                  </select>
                )}
              </Field>
              {draft.goals.length > 1 && (
                <QuietButton
                  onClick={() => update({ goals: draft.goals.filter((_, i) => i !== index) })}
                >
                  Remove goal {index + 1}
                </QuietButton>
              )}
            </div>
          ))}
          <QuietButton
            disabled={draft.goals.length >= LIMITS.goals}
            onClick={() => update({ goals: [...draft.goals, { text: "", priority: "medium" }] })}
          >
            Add goal
          </QuietButton>
        </fieldset>
        {formError && (
          <p role="alert" className="text-danger">
            {formError}
          </p>
        )}
        <div className="flex gap-3">
          <PrimaryButton type="submit">{busy ? "Saving…" : "Save changes"}</PrimaryButton>
          <QuietButton onClick={onCancel}>Cancel</QuietButton>
        </div>
      </fieldset>
    </form>
  );
}
