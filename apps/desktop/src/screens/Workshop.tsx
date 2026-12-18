import { useCallback, useState, type Dispatch } from "react";

import { PrimaryButton, QuietButton } from "../components/Field";
import { WorkshopEditor } from "../components/WorkshopEditor";
import {
  CATEGORIES,
  DEFAULT_LOOK,
  optionFor,
  sameLook,
  type WorkshopAction,
  type WorkshopState,
} from "../lib/workshop";

interface WorkshopProps {
  state: WorkshopState;
  dispatch: Dispatch<WorkshopAction>;
  /** False when the last change could not be written to this device's storage. */
  saved: boolean;
  /** True while the look the user confirmed is still the look on the stage. */
  kept: boolean;
  /** Opens the agent wizard with this look. */
  onCreateAgent: () => void;
}

/**
 * Character Workshop (CHW-1 … CHW-3): design the character's look locally. No API and no
 * provider; the look is saved on this device (see `lib/lookStore.ts`) and never uploaded.
 * The editor itself is shared with the wizard's look step (`components/WorkshopEditor.tsx`).
 */
export function Workshop({ state, dispatch, saved, kept, onCreateAgent }: WorkshopProps) {
  const atDefault = sameLook(state.look, DEFAULT_LOOK);
  // What a screen reader reads out after a change (CHW-9a). It starts empty, so the first
  // render announces nothing.
  const [announcement, setAnnouncement] = useState("");
  // A live region does not read out a text equal to the one it holds, so a repeated message
  // (two undos in a row) gets a trailing no-break space to count as new.
  const announce = useCallback((text: string) => {
    setAnnouncement((previous) => (previous === text ? `${text}\u00a0` : text));
  }, []);

  return (
    <article className="mx-auto flex max-w-[80rem] flex-col gap-5 px-6 py-6 lg:h-[calc(100vh-4.5rem)]">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h1 className="text-3xl">Character Workshop</h1>
        <p className="text-muted">Pick a look, then drag the character to see every side.</p>
      </div>

      <p className="sr-only" role="status" aria-live="polite" aria-atomic="true">
        {announcement}
      </p>

      <WorkshopEditor state={state} dispatch={dispatch} announce={announce} />

      <footer className="flex flex-wrap items-center justify-between gap-3 rounded-[var(--radius-block)] bg-surface px-5 py-3 ring-1 ring-rule">
        <div className="flex gap-2">
          <QuietButton
            disabled={state.past.length === 0}
            onClick={() => {
              dispatch({ type: "undo" });
              announce("Undone");
            }}
          >
            <span aria-hidden="true">↶</span> Undo
          </QuietButton>
          <QuietButton
            disabled={atDefault}
            onClick={() => {
              dispatch({ type: "reset" });
              announce("Reset to the default look");
            }}
          >
            <span aria-hidden="true">⟲</span> Reset
          </QuietButton>
        </div>
        <p className="text-sm text-muted" aria-live="polite">
          {kept && saved
            ? `Look saved on this device: ${CATEGORIES.map(({ id }) => optionFor(id, state.look[id]).label).join(", ")}.`
            : saved
              ? "Changes are saved on this device only."
              : "Could not save on this device; changes last until the app closes."}
        </p>
        <PrimaryButton onClick={onCreateAgent}>Create an agent with this look</PrimaryButton>
      </footer>
    </article>
  );
}
