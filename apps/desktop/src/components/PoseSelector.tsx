import { useRef, type KeyboardEvent } from "react";

import { POSES, type PoseId } from "../lib/poses";

interface PoseSelectorProps {
  pose: PoseId;
  onPose: (pose: PoseId) => void;
}

/**
 * Character Workshop (CHW-6): the preview pose. It only moves the character in the 3D view:
 * it is not part of the look, so it is never saved and never enters the undo history.
 */
export function PoseSelector({ pose, onPose }: PoseSelectorProps) {
  const buttons = useRef<(HTMLButtonElement | null)[]>([]);

  function onKeyDown(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    const last = POSES.length - 1;
    const target = {
      ArrowRight: index === last ? 0 : index + 1,
      ArrowDown: index === last ? 0 : index + 1,
      ArrowLeft: index === 0 ? last : index - 1,
      ArrowUp: index === 0 ? last : index - 1,
      Home: 0,
      End: last,
    }[event.key];
    if (target === undefined) return;
    event.preventDefault();
    const next = POSES[target];
    if (!next) return;
    onPose(next.id);
    buttons.current[target]?.focus();
  }

  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-[2rem] bg-white px-4 py-3 shadow-sm ring-1 ring-black/5">
      <span className="text-sm font-medium text-muted">Preview pose</span>
      <div role="radiogroup" aria-label="Preview pose" className="flex gap-2">
        {POSES.map((option, index) => {
          const checked = option.id === pose;
          return (
            <button
              key={option.id}
              ref={(element) => {
                buttons.current[index] = element;
              }}
              type="button"
              role="radio"
              aria-checked={checked}
              tabIndex={checked ? 0 : -1}
              onClick={() => onPose(option.id)}
              onKeyDown={(event) => onKeyDown(event, index)}
              className={`rounded-full px-4 py-1.5 text-sm font-medium transition ${
                checked
                  ? "bg-[#2f7d47] text-white shadow-sm"
                  : "bg-[#fbf6ec] text-ink ring-1 ring-black/10 hover:bg-[#f4ecda]"
              }`}
            >
              {option.label}
            </button>
          );
        })}
      </div>
      <p className="text-xs text-muted">
        A pose for the preview only: it is not saved with the look.
      </p>
    </div>
  );
}
