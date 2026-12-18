import { useCallback, useState, type Dispatch } from "react";

import { POSES, type PoseId } from "../lib/poses";
import {
  PALETTE,
  PART_HEADING,
  optionFor,
  type CategoryId,
  type ColourCategoryId,
  type PanelTabId,
  type WorkshopAction,
  type WorkshopState,
} from "../lib/workshop";
import { CharacterStage } from "./CharacterStage";
import { CustomizePanel } from "./CustomizePanel";
import { PoseSelector } from "./PoseSelector";

interface WorkshopEditorProps {
  state: WorkshopState;
  dispatch: Dispatch<WorkshopAction>;
  /**
   * The live region of the page, when the page has one. The editor announces through it, so
   * a page never shows two live regions that say different things.
   */
  announce?: ((text: string) => void) | undefined;
}

/** The name of a palette colour; a colour outside the palette is read out as its hex. */
function colourLabel(hex: string): string {
  return PALETTE.find((entry) => entry.hex === hex)?.label ?? hex;
}

/**
 * The workshop editor: the 3D stage, the pose preview and the options panel. It is the same
 * editor in the workshop page and in the wizard's look step, so it holds no page of its own:
 * the look and the undo history come from the app, the tab and the preview pose are local.
 */
export function WorkshopEditor({ state, dispatch, announce: announceOuter }: WorkshopEditorProps) {
  const [tab, setTab] = useState<PanelTabId>("body");
  // The preview pose (CHW-6) only moves the character in the 3D view: it is not part of the
  // look, so it is never saved and never enters the undo history.
  const [pose, setPose] = useState<PoseId>("neutral");
  // What a screen reader reads out after a change (CHW-9a). It starts empty, so the first
  // render announces nothing. The page may own the live region; then the editor only sends
  // the words to it.
  const [own, setOwn] = useState("");
  // A live region does not read out a text equal to the one it holds, so a repeated message
  // (two undos in a row) gets a trailing no-break space to count as new.
  const announce = useCallback(
    (text: string) => {
      if (announceOuter) announceOuter(text);
      else setOwn((previous) => (previous === text ? `${text}\u00a0` : text));
    },
    [announceOuter],
  );

  const onSelect = useCallback(
    (category: CategoryId, id: string) => {
      dispatch({ type: "select", category, id });
      announce(`${PART_HEADING[category]}: ${optionFor(category, id).label}`);
    },
    [dispatch, announce],
  );
  const onColour = useCallback(
    (category: ColourCategoryId, hex: string) => {
      dispatch({ type: "setColour", category, hex });
      announce(`${PART_HEADING[category]} colour: ${colourLabel(hex)}`);
    },
    [dispatch, announce],
  );
  const onClearColour = useCallback(
    (category: ColourCategoryId) => {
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

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-5">
      {!announceOuter && (
        <p className="sr-only" role="status" aria-live="polite" aria-atomic="true">
          {own}
        </p>
      )}

      <div className="grid min-h-0 flex-1 gap-5 lg:grid-cols-[minmax(0,1fr)_22rem] xl:grid-cols-[minmax(0,1fr)_25rem]">
        <div className="flex min-h-0 flex-col gap-3">
          <CharacterStage look={state.look} pose={pose} />
          <PoseSelector pose={pose} onPose={onPose} />
        </div>
        <aside className="min-h-0 overflow-y-auto rounded-[var(--radius-block)] bg-surface p-4 ring-1 ring-rule">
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
    </div>
  );
}
