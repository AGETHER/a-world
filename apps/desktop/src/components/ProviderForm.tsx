import { useEffect, useState } from "react";

import { commands } from "../api";
import type { ProviderPreset_Serialize, ProviderView_Serialize } from "../bindings";
import { describe, type FieldErrors } from "../lib/result";
import { Field, inputClass, PrimaryButton, QuietButton } from "./Field";

interface ProviderFormProps {
  /** Saved profiles, for the embeddings partner choice. */
  saved: ProviderView_Serialize[];
  /** Called with the saved profile and the models the test found (if run). */
  onSaved: (view: ProviderView_Serialize, models: string[]) => void;
  onCancel: () => void;
}

/**
 * Adds a provider. The API key lives only in this form's state and is cleared as soon as it
 * has been handed to the backend, which stores it in the OS keychain.
 */
export function ProviderForm({ saved, onSaved, onCancel }: ProviderFormProps) {
  const [presets, setPresets] = useState<ProviderPreset_Serialize[]>([]);
  const [preset, setPreset] = useState("");
  const [label, setLabel] = useState("");
  const [kind, setKind] = useState("openai_compatible");
  const [baseUrl, setBaseUrl] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [embeddingProvider, setEmbeddingProvider] = useState("");
  const [models, setModels] = useState<string[] | null>(null);
  const [testModel, setTestModel] = useState("");
  const [errors, setErrors] = useState<FieldErrors>({});
  const [busy, setBusy] = useState<"test" | "save" | null>(null);
  const [status, setStatus] = useState("");

  useEffect(() => {
    void commands.providerPresets().then(setPresets);
  }, []);

  const chosen = presets.find((p) => p.label === preset);
  const local = chosen?.local ?? /\/\/(localhost|127\.0\.0\.1|\[::1\])/.test(baseUrl);
  // The backend accepts plain http:// only for this computer or the local network.
  const plainHttp = !local && /^http:\/\//i.test(baseUrl.trim());

  function applyPreset(name: string) {
    setPreset(name);
    const p = presets.find((x) => x.label === name);
    if (!p) return;
    setLabel(p.label);
    setKind(p.kind);
    setBaseUrl(p.base_url);
    setTestModel(p.chat_model ?? "");
    setModels(null);
    setErrors({});
    setStatus("");
  }

  function input() {
    return {
      id: null,
      label,
      kind,
      base_url: baseUrl,
      embedding_provider: embeddingProvider || null,
    };
  }

  async function test() {
    setBusy("test");
    setStatus("");
    setErrors({});
    const result = await commands.testProvider(input(), apiKey || null, testModel || null);
    setBusy(null);
    if (result.status === "ok") {
      setModels(result.data);
      setStatus(
        result.data.length === 0
          ? "Connected, but the provider lists no models."
          : `Connected. ${result.data.length} models available.`,
      );
    } else {
      setModels(null);
      setErrors({ [result.error.field ?? "form"]: describe(result.error) });
    }
  }

  async function save() {
    setBusy("save");
    setErrors({});
    const result = await commands.saveProvider(input(), apiKey || null);
    setBusy(null);
    if (result.status === "ok") {
      // The key now lives in the OS keychain only.
      setApiKey("");
      onSaved(result.data, models ?? []);
    } else {
      setErrors({ [result.error.field ?? "form"]: describe(result.error) });
    }
  }

  const needsKey = chosen?.needs_key ?? !local;
  const embeddingChoices = saved.filter((s) => s.profile.kind !== "anthropic");

  return (
    <section
      aria-labelledby="provider-form-title"
      className="flex flex-col gap-5 border-t border-rule pt-6"
    >
      <h3 id="provider-form-title" className="text-xl">
        Add a provider
      </h3>
      <Field label="Start from">
        {({ id }) => (
          <select
            id={id}
            className={inputClass}
            value={preset}
            onChange={(e) => applyPreset(e.target.value)}
          >
            <option value="">Choose a preset…</option>
            {presets.map((p) => (
              <option key={p.label} value={p.label}>
                {p.label} {p.local ? "(on this computer)" : "(cloud)"}
              </option>
            ))}
          </select>
        )}
      </Field>
      <Field label="Name" error={errors.label}>
        {({ id, invalid }) => (
          <input
            id={id}
            className={inputClass}
            value={label}
            aria-invalid={invalid}
            onChange={(e) => setLabel(e.target.value)}
          />
        )}
      </Field>
      <Field
        label="Address"
        help="The API base URL, for example http://localhost:11434/v1."
        error={errors.base_url}
      >
        {({ id, describedBy, invalid }) => (
          <input
            id={id}
            className={inputClass}
            value={baseUrl}
            inputMode="url"
            spellCheck={false}
            aria-invalid={invalid}
            aria-describedby={describedBy}
            onChange={(e) => {
              setBaseUrl(e.target.value);
              setModels(null);
            }}
          />
        )}
      </Field>
      {needsKey && (
        <Field
          label="API key"
          help="Stored in your system keychain. A-WORLD never shows it again."
          error={errors.api_key}
        >
          {({ id, describedBy, invalid }) => (
            <input
              id={id}
              type="password"
              autoComplete="off"
              spellCheck={false}
              className={inputClass}
              value={apiKey}
              aria-invalid={invalid}
              aria-describedby={describedBy}
              onChange={(e) => setApiKey(e.target.value)}
            />
          )}
        </Field>
      )}
      {kind === "anthropic" && (
        <Field label="Model to test with" error={errors.chat_model}>
          {({ id, invalid }) => (
            <input
              id={id}
              className={inputClass}
              value={testModel}
              aria-invalid={invalid}
              onChange={(e) => setTestModel(e.target.value)}
            />
          )}
        </Field>
      )}
      <Field
        label="Embeddings from"
        help={
          kind === "anthropic"
            ? "Anthropic has no embeddings. Choose another saved provider for the agent's memory."
            : "Leave as is to use this provider for embeddings too."
        }
        error={errors.embedding_provider}
      >
        {({ id, describedBy, invalid }) => (
          <select
            id={id}
            className={inputClass}
            value={embeddingProvider}
            aria-invalid={invalid}
            aria-describedby={describedBy}
            onChange={(e) => setEmbeddingProvider(e.target.value)}
          >
            <option value="">This provider</option>
            {embeddingChoices.map((s) => (
              <option key={s.profile.id} value={s.profile.id}>
                {s.profile.label}
              </option>
            ))}
          </select>
        )}
      </Field>
      {!local && (
        <p className="border-l-2 border-accent pl-3 text-sm">
          A cloud provider receives the agent&apos;s private data in every prompt: its personality,
          goals and recalled memories.
        </p>
      )}
      {plainHttp && (
        <p className="border-l-2 border-danger pl-3 text-sm">
          This address uses plain http://, so the API key and the agent&apos;s prompts cross your
          network unencrypted. Use https:// if the server supports it.
        </p>
      )}
      {(errors.form || status) && (
        <p
          role={errors.form ? "alert" : "status"}
          className={errors.form ? "text-danger" : "text-muted"}
        >
          {errors.form ?? status}
        </p>
      )}
      {models && models.length > 0 && (
        <details className="text-sm">
          <summary className="cursor-pointer">Models this provider offers</summary>
          <ul className="mt-2 columns-2 text-muted">
            {models.map((m) => (
              <li key={m}>{m}</li>
            ))}
          </ul>
        </details>
      )}
      <div className="flex flex-wrap items-center gap-3">
        <QuietButton onClick={() => void test()} disabled={busy !== null || !baseUrl}>
          {busy === "test" ? "Testing…" : "Test connection"}
        </QuietButton>
        <PrimaryButton onClick={() => void save()} disabled={busy !== null || !label || !baseUrl}>
          {busy === "save" ? "Saving…" : "Save provider"}
        </PrimaryButton>
        <QuietButton onClick={onCancel} disabled={busy !== null}>
          Cancel
        </QuietButton>
      </div>
    </section>
  );
}
