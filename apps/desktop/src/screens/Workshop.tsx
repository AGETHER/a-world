import { useCallback, useState, type Dispatch } from "react";

import { CharacterStage } from "../components/CharacterStage";
import { CustomizePanel } from "../components/CustomizePanel";
import { PoseSelector } from "../components/PoseSelector";
import { POSES, type PoseId } from "../lib/poses";
import {
  CATEGORIES,
  DEFAULT_LOOK,
  PALETTE,
  PART_HEADING,
  optionFor,
  sameLook,
  type CategoryId,
  type ColourCategoryId,
  type PanelTabId,
  type WorkshopAction,
  type WorkshopState,
} from "../lib/workshop";

interface WorkshopProps {
  state: WorkshopState;
  dispatch: Dispatch<WorkshopAction>;
  /** False when the last change could not be written to this device's storage. */
  saved: boolean;
}

/** The name of a palette colour; a colour outside the palette is read out as its hex. */
function colourLabel(hex: string): string {
  return PALETTE.find((entry) => entry.hex === hex)?.label ?? hex;
}

/**
 * Character Workshop (CHW-1 … CHW-3): design the character's look locally. No API and no
 * provider; the look is saved on this device (see `lib/lookStore.ts`) and never uploaded.
 */
export function Workshop({ state, dispatch, saved }: WorkshopProps) {
  const [tab, setTab] = useState<PanelTabId>("body");
  const [kept, setKept] = useState(false);
  // The preview pose (CHW-6) only moves the character in the 3D view: it is not part of the
  // look, so it is never saved and never enters the undo history.
  const [pose, setPose] = useState<PoseId>("neutral");
  // What a screen reader reads out after a change (CHW-9a). It starts empty, so the first
  // render announces nothing.
  const [announcement, setAnnouncement] = useState("");
  // A live region does not read out a text equal to the one it holds, so a repeated message
  // (two undos in a row) gets a trailing no-break space to count as new.
  const announce = useCallback((text: string) => {
    setAnnouncement((previous) => (previous === text ? `${text}\u00a0` : text));
  }, []);
  const atDefault = sameLook(state.look, DEFAULT_LOOK);
  const onSelect = useCallback(
    (category: CategoryId, id: string) => {
      setKept(false);
      dispatch({ type: "select", category, id });
      announce(`${PART_HEADING[category]}: ${optionFor(category, id).label}`);
    },
    [dispatch, announce],
  );
  const onColour = useCallback(
    (category: ColourCategoryId, hex: string) => {
      setKept(false);
      dispatch({ type: "setColour", category, hex });
      announce(`${PART_HEADING[category]} colour: ${colourLabel(hex)}`);
    },
    [dispatch, announce],
  );
  const onClearColour = useCallback(
    (category: ColourCategoryId) => {
      setKept(false);
      dispatch({ type: "clearColour", category });
      announce(`${PART_HEADING[category]} colour: Default`);
    },
    [dispatch, announce],
  );
  const onPose = useCallback(
    (next: PoseId) => {
      setPose(next);
      const label = POSES.find((option) => option.id === next)?.label ?? next;
      announce(`Preview pose: ${label}`);
    },
    [announce],
  );

  const control =
    "inline-flex items-center gap-2 rounded-full px-5 py-2.5 font-medium transition disabled:cursor-not-allowed disabled:opacity-45";

  return (
    <article className="mx-auto flex max-w-[80rem] flex-col gap-5 px-6 py-6 lg:h-[calc(100vh-4.5rem)]">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h1 className="text-3xl">Character Workshop</h1>
        <p className="text-muted">Pick a look, then drag the character to see every side.</p>
      </div>

      <p className="sr-only" role="status" aria-live="polite" aria-atomic="true">
        {announcement}
      </p>

      <div className="grid min-h-0 flex-1 gap-5 lg:grid-cols-[minmax(0,1fr)_22rem] xl:grid-cols-[minmax(0,1fr)_25rem]">
        <div className="flex min-h-0 flex-col gap-3">
          <CharacterStage look={state.look} pose={pose} />
          <PoseSelector pose={pose} onPose={onPose} />
        </div>
        <aside className="min-h-0 overflow-y-auto rounded-[2rem] bg-white p-4 shadow-sm ring-1 ring-black/5">
          <CustomizePanel
            look={state.look}
            tab={tab}
            onTab={setTab}
            onSelect={onSelect}
            onColour={onColour}
            onClearColour={onClearColour}
          />
        </aside>
      </div>

      <footer className="flex flex-wrap items-center justify-between gap-3 rounded-[2rem] bg-[#fdf4e3] px-5 py-3">
        <div className="flex gap-2">
          <button
            type="button"
            className={`${control} bg-white text-ink ring-1 ring-black/10 hover:bg-[#fffaf0]`}
            disabled={state.past.length === 0}
            onClick={() => {
              setKept(false);
              dispatch({ type: "undo" });
              announce("Undone");
            }}
          >
            <span aria-hidden="true">↶</span> Undo
          </button>
          <button
            type="button"
            className={`${control} bg-white text-ink ring-1 ring-black/10 hover:bg-[#fffaf0]`}
            disabled={atDefault}
            onClick={() => {
              setKept(false);
              dispatch({ type: "reset" });
              announce("Reset to the default look");
            }}
          >
            <span aria-hidden="true">⟲</span> Reset
          </button>
        </div>
        <p className="text-sm text-muted" aria-live="polite">
          {kept && saved
            ? `Look saved on this device: ${CATEGORIES.map(({ id }) => optionFor(id, state.look[id]).label).join(", ")}.`
            : saved
              ? "Changes are saved on this device only."
              : "Could not save on this device; changes last until the app closes."}
        </p>
        <button
          type="button"
          className={`${control} bg-[#2f7d47] text-white shadow-sm hover:bg-[#276b3c]`}
          onClick={() => setKept(true)}
        >
          Continue <span aria-hidden="true">→</span>
        </button>
      </footer>
    </article>
  );
}
