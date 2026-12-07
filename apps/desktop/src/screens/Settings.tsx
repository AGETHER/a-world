import { useEffect, useState } from "react";

import { commands } from "../api";
import type { ProviderView_Serialize, SettingsDto } from "../bindings";
import { Field, inputClass, PrimaryButton, QuietButton } from "../components/Field";
import { ProviderForm } from "../components/ProviderForm";
import { describe, type FieldErrors } from "../lib/result";

/** Providers and default budgets (PRODUCT_SPEC F6). */
export function Settings() {
  const [providers, setProviders] = useState<ProviderView_Serialize[] | null>(null);
  const [settings, setSettings] = useState<SettingsDto | null>(null);
  const [adding, setAdding] = useState(false);
  const [errors, setErrors] = useState<FieldErrors>({});
  const [status, setStatus] = useState("");

  function refresh() {
    return Promise.all([commands.listProviders(), commands.getSettings()]).then(([p, s]) => {
      if (p.status === "ok") setProviders(p.data);
      if (s.status === "ok") setSettings(s.data);
    });
  }

  useEffect(() => {
    void Promise.all([commands.listProviders(), commands.getSettings()]).then(([p, s]) => {
      if (p.status === "ok") setProviders(p.data);
      if (s.status === "ok") setSettings(s.data);
    });
  }, []);

  async function remove(id: string) {
    const r = await commands.deleteProvider(id);
    if (r.status === "ok") {
      setStatus("Provider removed.");
      void refresh();
    } else {
      setErrors({ [`provider-${id}`]: describe(r.error) });
    }
  }

  async function saveBudgets() {
    if (!settings) return;
    setErrors({});
    const r = await commands.updateSettings(settings);
    if (r.status === "ok") {
      setSettings(r.data);
      setStatus("Settings saved.");
    } else {
      setErrors({ [r.error.field ?? "settings"]: describe(r.error) });
    }
  }

  const budget = (key: keyof SettingsDto["budgets"], value: string) =>
    settings &&
    setSettings({ ...settings, budgets: { ...settings.budgets, [key]: Number(value) } });

  return (
    <article className="mx-auto max-w-[42rem] px-8 py-10">
      <h1 className="text-3xl">Settings</h1>
      {status && (
        <p role="status" className="mt-4 text-muted">
          {status}
        </p>
      )}

      <section aria-labelledby="providers-title" className="mt-10">
        <h2 id="providers-title" className="text-2xl">
          Providers
        </h2>
        <p className="mt-2 text-muted">
          Where your agents think. API keys stay in your system keychain.
        </p>
        {providers === null && <p className="mt-4 text-muted">Loading providers…</p>}
        {providers && providers.length === 0 && !adding && (
          <p className="mt-4">No providers yet.</p>
        )}
        {providers && providers.length > 0 && (
          <ul className="mt-4 divide-y divide-rule border-y border-rule">
            {providers.map((p) => (
              <li key={p.profile.id} className="flex items-start justify-between gap-4 py-4">
                <div>
                  <p className="font-medium">{p.profile.label}</p>
                  <p className="text-sm text-muted">
                    {p.profile.base_url} · {p.local ? "on this computer" : "cloud"}
                    {p.has_key ? " · key stored" : ""}
                  </p>
                  {errors[`provider-${p.profile.id}`] && (
                    <p role="alert" className="mt-1 text-sm text-danger">
                      {errors[`provider-${p.profile.id}`]}
                    </p>
                  )}
                </div>
                <QuietButton
                  onClick={() => void remove(p.profile.id)}
                  aria-label={`Remove ${p.profile.label}`}
                >
                  Remove
                </QuietButton>
              </li>
            ))}
          </ul>
        )}
        <div className="mt-4">
          {adding ? (
            <ProviderForm
              saved={providers ?? []}
              onCancel={() => setAdding(false)}
              onSaved={() => {
                setAdding(false);
                setStatus("Provider saved.");
                void refresh();
              }}
            />
          ) : (
            <QuietButton onClick={() => setAdding(true)}>Add a provider</QuietButton>
          )}
        </div>
      </section>

      {settings && (
        <section aria-labelledby="budgets-title" className="mt-12 flex flex-col gap-5">
          <h2 id="budgets-title" className="text-2xl">
            Default budgets
          </h2>
          <p className="-mt-3 text-muted">
            Limits for each new agent. An agent pauses when it reaches its hourly limit.
          </p>
          <Field label="Model calls per hour" error={errors["budgets.calls_per_hour"]}>
            {({ id, invalid }) => (
              <input
                id={id}
                type="number"
                min={1}
                className={`${inputClass} max-w-40`}
                value={settings.budgets.calls_per_hour}
                aria-invalid={invalid}
                onChange={(e) => budget("calls_per_hour", e.target.value)}
              />
            )}
          </Field>
          <Field
            label="Output tokens per step"
            error={errors["budgets.max_output_tokens_per_step"]}
          >
            {({ id, invalid }) => (
              <input
                id={id}
                type="number"
                min={1}
                className={`${inputClass} max-w-40`}
                value={settings.budgets.max_output_tokens_per_step}
                aria-invalid={invalid}
                onChange={(e) => budget("max_output_tokens_per_step", e.target.value)}
              />
            )}
          </Field>
          <Field label="Context tokens per step" error={errors["budgets.max_context_tokens"]}>
            {({ id, invalid }) => (
              <input
                id={id}
                type="number"
                min={1}
                className={`${inputClass} max-w-40`}
                value={settings.budgets.max_context_tokens}
                aria-invalid={invalid}
                onChange={(e) => budget("max_context_tokens", e.target.value)}
              />
            )}
          </Field>
          {errors.settings && (
            <p role="alert" className="text-danger">
              {errors.settings}
            </p>
          )}
          <div>
            <PrimaryButton onClick={() => void saveBudgets()}>Save budgets</PrimaryButton>
          </div>
        </section>
      )}
    </article>
  );
}
