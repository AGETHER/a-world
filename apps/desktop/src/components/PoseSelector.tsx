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
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-[var(--radius-block)] bg-surface px-4 py-3 ring-1 ring-rule">
      <span className="text-sm font-semibold text-ink">Preview pose</span>
      <div role="radiogroup" aria-label="Preview pose" className="flex flex-wrap gap-2">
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
              className={`block-control border-2 px-3 py-1.5 text-sm font-semibold transition ${
                checked
                  ? "border-accent bg-accent text-accent-ink"
                  : "border-rule bg-surface text-ink"
              }`}
            >
              {option.label}
            </button>
          );
        })}
      </div>
      <p className="text-sm text-muted">
        A pose for the preview only: it is not saved with the look.
      </p>
    </div>
  );
}
