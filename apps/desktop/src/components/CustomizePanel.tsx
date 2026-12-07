import { useRef, type KeyboardEvent } from "react";

import { ColourPicker } from "./ColourPicker";
import { OptionPreview, TAB_ICON, isShapeCategory } from "./partArt";
import {
  NONE,
  OPTIONS,
  PANEL_TABS,
  PART_HEADING,
  isColourCategory,
  type CategoryId,
  type ColourCategoryId,
  type Look,
  type PanelTabId,
} from "../lib/workshop";

interface CustomizePanelProps {
  look: Look;
  tab: PanelTabId;
  onTab: (tab: PanelTabId) => void;
  onSelect: (category: CategoryId, id: string) => void;
  onColour: (category: ColourCategoryId, hex: string) => void;
  onClearColour: (category: ColourCategoryId) => void;
}

/** Tab tint per category: pastel background, readable ink. */
const TINT: Record<CategoryId, string> = {
  body: "aria-selected:bg-[#dcf1e2] aria-selected:text-[#1f5e33]",
  face: "aria-selected:bg-[#fde3df] aria-selected:text-[#8a2d22]",
  eyes: "aria-selected:bg-[#dbeefb] aria-selected:text-[#1d4f7a]",
  brows: "aria-selected:bg-[#f3e4d6] aria-selected:text-[#5b3519]",
  nose: "aria-selected:bg-[#d8f3ea] aria-selected:text-[#17604a]",
  mouth: "aria-selected:bg-[#fdeccb] aria-selected:text-[#7a5200]",
  skin: "aria-selected:bg-[#fbe3d0] aria-selected:text-[#8a4b1f]",
  hair: "aria-selected:bg-[#fde3df] aria-selected:text-[#8a2d22]",
  beard: "aria-selected:bg-[#f3e4d6] aria-selected:text-[#5b3519]",
  clothing: "aria-selected:bg-[#dcf1e2] aria-selected:text-[#1f5e33]",
  dresses: "aria-selected:bg-[#fdeccb] aria-selected:text-[#7a5200]",
  shoes: "aria-selected:bg-[#dbeefb] aria-selected:text-[#1d4f7a]",
  accessories: "aria-selected:bg-[#d8f3ea] aria-selected:text-[#17604a]",
};

function Icon({ category }: { category: CategoryId }) {
  return (
    <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
      {TAB_ICON[category]}
    </svg>
  );
}

export function CustomizePanel({
  look,
  tab,
  onTab,
  onSelect,
  onColour,
  onClearColour,
}: CustomizePanelProps) {
  const tabs = useRef<Partial<Record<PanelTabId, HTMLButtonElement | null>>>({});
  const current = PANEL_TABS.find((t) => t.id === tab) ?? PANEL_TABS[0];

  function onTabKey(event: KeyboardEvent<HTMLButtonElement>) {
    const index = PANEL_TABS.findIndex((t) => t.id === tab);
    const last = PANEL_TABS.length - 1;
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
    const next = PANEL_TABS[target];
    if (!next) return;
    onTab(next.id);
    tabs.current[next.id]?.focus();
  }

  return (
    <div className="flex flex-col gap-3">
      <div role="tablist" aria-label="Customise" className="grid grid-cols-3 gap-1.5">
        {PANEL_TABS.map(({ id, label, parts }) => (
          <button
            key={id}
            ref={(el) => {
              tabs.current[id] = el;
            }}
            type="button"
            role="tab"
            id={`chw-tab-${id}`}
            aria-selected={id === tab}
            aria-controls="chw-options"
            tabIndex={id === tab ? 0 : -1}
            onClick={() => onTab(id)}
            onKeyDown={onTabKey}
            className={`flex flex-col items-center gap-0.5 rounded-xl px-1 py-1.5 text-[11px] leading-tight font-medium text-muted transition hover:bg-[#fbf6ec] ${
              TINT[parts[0] ?? "body"]
            }`}
          >
            <Icon category={parts[0] ?? "body"} />
            {label}
          </button>
        ))}
      </div>

      <div
        role="tabpanel"
        id="chw-options"
        aria-labelledby={`chw-tab-${current.id}`}
        className="rounded-3xl bg-[#fbf7ef] p-3"
      >
        {current.parts.map((part) => (
          <section key={part} className="mb-3 last:mb-0">
            <h3 className="mb-1.5 px-1 text-[11px] font-semibold tracking-wide text-muted uppercase">
              {PART_HEADING[part]}
            </h3>
            <div
              role="radiogroup"
              aria-label={`${PART_HEADING[part]} options`}
              className="grid grid-cols-2 gap-2"
            >
              {OPTIONS[part].map((option) => {
                const checked = look[part] === option.id;
                return (
                  <button
                    key={option.id}
                    type="button"
                    role="radio"
                    aria-checked={checked}
                    onClick={() => onSelect(part, option.id)}
                    className={`relative flex flex-col items-center gap-1 rounded-2xl bg-white px-2 py-2 text-center text-xs shadow-sm transition hover:-translate-y-0.5 ${
                      checked ? "ring-[3px] ring-[#2f7d47]" : "ring-1 ring-black/5"
                    }`}
                  >
                    {isShapeCategory(part) ? (
                      <OptionPreview option={option} />
                    ) : (
                      <span
                        aria-hidden="true"
                        className="h-9 w-9 rounded-full ring-1 ring-black/10"
                        style={{
                          background:
                            option.id === NONE
                              ? "linear-gradient(135deg, #fffdf8 46%, #ef6f5e 46%, #ef6f5e 54%, #fffdf8 54%)"
                              : option.color,
                        }}
                      />
                    )}
                    <span className="leading-tight">{option.label}</span>
                    {checked && (
                      <span
                        aria-hidden="true"
                        className="absolute top-1 right-1 grid h-4 w-4 place-items-center rounded-full bg-[#2f7d47] text-[10px] text-white"
                      >
                        ✓
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
            {isColourCategory(part) && (
              <ColourPicker
                category={part}
                look={look}
                onColour={onColour}
                onClear={onClearColour}
              />
            )}
          </section>
        ))}
      </div>
    </div>
  );
}
