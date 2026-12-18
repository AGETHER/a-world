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
      <div role="tablist" aria-label="Customise" className="flex flex-wrap gap-2">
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
            className={`block-control inline-flex items-center gap-2 border-2 px-3 py-1.5 text-sm leading-tight font-semibold transition ${
              id === tab
                ? "border-accent bg-accent-soft text-ink ring-2 ring-accent"
                : "border-rule bg-surface text-ink"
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
        className="rounded-[var(--radius-block)] bg-well p-3"
      >
        {current.parts.map((part) => (
          <section key={part} className="mb-3 last:mb-0">
            <h3 className="mb-1.5 px-1 text-sm font-bold text-ink">{PART_HEADING[part]}</h3>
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
                    className={`relative flex flex-col items-center gap-1 rounded-[var(--radius-block)] bg-surface px-2 py-2 text-center text-xs text-ink transition ${
                      checked ? "ring-[3px] ring-accent" : "ring-1 ring-rule"
                    }`}
                  >
                    {isShapeCategory(part) ? (
                      <OptionPreview option={option} />
                    ) : (
                      <span
                        aria-hidden="true"
                        className="h-9 w-9 rounded-full ring-1 ring-rule"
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
                        className="absolute top-1 right-1 grid h-4 w-4 place-items-center rounded-full bg-accent text-[10px] text-accent-ink"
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
