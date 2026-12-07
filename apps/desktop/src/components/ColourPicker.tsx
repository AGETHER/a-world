import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";

import { normaliseHex, swatchEdge } from "../lib/colour";
import {
  NONE,
  PALETTE,
  PART_HEADING,
  optionFor,
  type ColourCategoryId,
  type Look,
} from "../lib/workshop";

interface ColourPickerProps {
  category: ColourCategoryId;
  look: Look;
  onColour: (category: ColourCategoryId, hex: string) => void;
  onClear: (category: ColourCategoryId) => void;
}

interface Swatch {
  key: string;
  label: string;
  hex: string;
  checked: boolean;
  pick: () => void;
}

/**
 * Character Workshop (CHW-4): the colour of one category. A curated palette, the option's
 * own colour ("Default"), a hex field and the system colour picker. Every change goes
 * through the reducer, which validates the hex again.
 */
export function ColourPicker({ category, look, onColour, onClear }: ColourPickerProps) {
  const heading = PART_HEADING[category];
  const option = optionFor(category, look[category]);
  const custom = look.colours[category];
  const inPalette = PALETTE.some((p) => p.hex === custom);
  // The hex field edits a draft of the current custom colour. When the colour changes from
  // elsewhere (a swatch, undo, reset), the draft and its error start again from it.
  const [edit, setEdit] = useState({ base: custom, text: custom ?? "", error: "" });
  const current = edit.base === custom ? edit : { base: custom, text: custom ?? "", error: "" };
  const draft = current.text;
  const error = current.error;
  const buttons = useRef<(HTMLButtonElement | null)[]>([]);
  const native = useRef<HTMLInputElement>(null);
  const inputId = useId();
  const errorId = useId();

  // The system picker fires `input` while the user drags and `change` once it is closed:
  // only `change` updates the look, so a drag does not fill the undo history.
  useEffect(() => {
    const input = native.current;
    if (!input) return;
    const onChange = () => onColour(category, input.value);
    input.addEventListener("change", onChange);
    return () => input.removeEventListener("change", onChange);
  }, [category, onColour]);

  useEffect(() => {
    if (native.current) native.current.value = custom ?? option.color;
  }, [custom, option.color]);

  // Picking a swatch also restarts the hex field from the picked colour, so an unapplied
  // draft (or its error) never comes back when the colour later returns to an old value.
  function pickSwatch(hex: string | undefined) {
    setEdit({ base: hex, text: hex ?? "", error: "" });
    if (hex === undefined) onClear(category);
    else onColour(category, hex);
  }

  const swatches: Swatch[] = [
    {
      key: "default",
      label: `Default (${option.color})`,
      hex: option.color,
      checked: custom === undefined,
      pick: () => pickSwatch(undefined),
    },
    ...PALETTE.map((p) => ({
      key: p.id,
      label: `${p.label} (${p.hex})`,
      hex: p.hex,
      checked: custom === p.hex,
      pick: () => pickSwatch(p.hex),
    })),
  ];
  if (custom !== undefined && !inPalette)
    swatches.push({
      key: "custom",
      label: `Custom (${custom})`,
      hex: custom,
      checked: true,
      pick: () => undefined,
    });
  const active = Math.max(
    0,
    swatches.findIndex((s) => s.checked),
  );

  function onKey(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    const last = swatches.length - 1;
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
    swatches[target]?.pick();
    buttons.current[target]?.focus();
  }

  function apply() {
    const hex = normaliseHex(draft.trim());
    if (!hex) {
      setEdit({ ...current, error: "Use a hex colour such as #e07a5f or #e75." });
      return;
    }
    setEdit({ base: hex, text: hex, error: "" });
    onColour(category, hex);
  }

  return (
    <section className="mt-3">
      <h3 className="mb-1.5 px-1 text-[11px] font-semibold tracking-wide text-muted uppercase">
        {heading} colour
      </h3>
      {look[category] === NONE && (
        <p className="mb-1.5 px-1 text-xs text-muted">
          No {heading.toLowerCase()} picked: the colour shows once you pick one.
        </p>
      )}
      <div
        role="radiogroup"
        aria-label={`${heading} colour`}
        className="grid grid-cols-7 gap-1.5 rounded-2xl bg-white p-2 shadow-sm ring-1 ring-black/5"
      >
        {swatches.map((swatch, i) => (
          <button
            key={swatch.key}
            ref={(el) => {
              buttons.current[i] = el;
            }}
            type="button"
            role="radio"
            aria-checked={swatch.checked}
            aria-label={swatch.label}
            title={swatch.label}
            tabIndex={i === active ? 0 : -1}
            onClick={swatch.pick}
            onKeyDown={(e) => onKey(e, i)}
            className={`grid h-8 w-8 place-items-center rounded-full ${
              swatch.checked ? "ring-[3px] ring-[#2f7d47] ring-offset-2" : ""
            }`}
          >
            <span
              aria-hidden="true"
              className="h-6 w-6 rounded-full border-2"
              style={{ background: swatch.hex, borderColor: swatchEdge(swatch.hex) }}
            />
          </button>
        ))}
      </div>

      <div className="mt-2 flex flex-wrap items-end gap-2 px-1">
        <div className="flex flex-col gap-1">
          <label htmlFor={inputId} className="text-xs text-muted">
            Custom hex colour
          </label>
          <input
            id={inputId}
            value={draft}
            placeholder="#e07a5f"
            spellCheck={false}
            maxLength={7}
            aria-invalid={error ? true : undefined}
            aria-describedby={error ? errorId : undefined}
            onChange={(e) => setEdit({ ...current, text: e.target.value, error: "" })}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                apply();
              }
            }}
            className="w-28 rounded-lg bg-white px-2 py-1.5 font-mono text-sm ring-1 ring-black/15 aria-[invalid=true]:ring-2 aria-[invalid=true]:ring-[#b3261e]"
          />
        </div>
        <button
          type="button"
          onClick={apply}
          className="rounded-full bg-white px-3 py-1.5 text-sm ring-1 ring-black/15 hover:bg-[#fffaf0]"
        >
          Apply
        </button>
        <input
          ref={native}
          type="color"
          aria-label={`Pick a custom ${heading.toLowerCase()} colour`}
          defaultValue={custom ?? option.color}
          className="h-8 w-10 cursor-pointer rounded-lg bg-white ring-1 ring-black/15"
        />
      </div>
      {error && (
        <p id={errorId} role="alert" className="mt-1 px-1 text-xs text-[#b3261e]">
          {error}
        </p>
      )}
    </section>
  );
}
