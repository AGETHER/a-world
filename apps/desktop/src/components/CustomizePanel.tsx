import { useRef, type KeyboardEvent, type ReactNode } from "react";

import { CATEGORIES, NONE, OPTIONS, type CategoryId, type Look } from "../lib/workshop";

interface CustomizePanelProps {
  look: Look;
  category: CategoryId;
  onCategory: (category: CategoryId) => void;
  onSelect: (category: CategoryId, id: string) => void;
}

/** Tab tint per category: pastel background, readable ink. */
const TINT: Record<CategoryId, string> = {
  hair: "aria-selected:bg-[#fde3df] aria-selected:text-[#8a2d22]",
  beard: "aria-selected:bg-[#f3e4d6] aria-selected:text-[#5b3519]",
  clothing: "aria-selected:bg-[#dcf1e2] aria-selected:text-[#1f5e33]",
  dresses: "aria-selected:bg-[#fdeccb] aria-selected:text-[#7a5200]",
  shoes: "aria-selected:bg-[#dbeefb] aria-selected:text-[#1d4f7a]",
  accessories: "aria-selected:bg-[#d8f3ea] aria-selected:text-[#17604a]",
};

const stroke = {
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.8,
  strokeLinecap: "round",
  strokeLinejoin: "round",
} as const;

const ICONS: Record<CategoryId, ReactNode> = {
  hair: (
    <path
      {...stroke}
      d="M5 14c0-5 3-8 7-8s7 3 7 8M5 14c2-1 3-3 3-5m3 1c1-1 2-2 2-4m2 4c1 1 3 2 4 4"
    />
  ),
  beard: <path {...stroke} d="M6 8v4c0 4 3 7 6 7s6-3 6-7V8M9 13c1 1 2 1.3 3 1.3S14 14 15 13" />,
  clothing: (
    <path {...stroke} d="M9 4 4 7l2 4 2-1v10h8V10l2 1 2-4-5-3c0 1.7-1.3 3-3 3S9 5.7 9 4Z" />
  ),
  dresses: <path {...stroke} d="M10 3h4l-1 5 6 12H5l6-12-1-5Z" />,
  shoes: <path {...stroke} d="M3 16v-5h6c1 2 3 3 6 3h3c2 0 3 1 3 2v1H3Zm0 0v2h18" />,
  accessories: (
    <g {...stroke}>
      <circle cx="7" cy="13" r="3.2" />
      <circle cx="17" cy="13" r="3.2" />
      <path d="M10.2 13h3.6M3.8 13 3 10m17.2 3 .8-3" />
    </g>
  ),
};

function Icon({ category }: { category: CategoryId }) {
  return (
    <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
      {ICONS[category]}
    </svg>
  );
}

export function CustomizePanel({ look, category, onCategory, onSelect }: CustomizePanelProps) {
  const tabs = useRef<Partial<Record<CategoryId, HTMLButtonElement | null>>>({});
  const current = CATEGORIES.find((c) => c.id === category) ?? CATEGORIES[0];

  function onTabKey(event: KeyboardEvent<HTMLButtonElement>) {
    const index = CATEGORIES.findIndex((c) => c.id === category);
    const last = CATEGORIES.length - 1;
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
    const next = CATEGORIES[target];
    if (!next) return;
    onCategory(next.id);
    tabs.current[next.id]?.focus();
  }

  return (
    <div className="flex flex-col gap-4">
      <div role="tablist" aria-label="Customise" className="grid grid-cols-3 gap-2">
        {CATEGORIES.map(({ id, label }) => (
          <button
            key={id}
            ref={(el) => {
              tabs.current[id] = el;
            }}
            type="button"
            role="tab"
            id={`chw-tab-${id}`}
            aria-selected={id === category}
            aria-controls="chw-options"
            tabIndex={id === category ? 0 : -1}
            onClick={() => onCategory(id)}
            onKeyDown={onTabKey}
            className={`flex flex-col items-center gap-1 rounded-2xl px-2 py-2.5 text-sm font-medium text-muted transition hover:bg-[#fbf6ec] ${TINT[id]}`}
          >
            <Icon category={id} />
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
        <div
          role="radiogroup"
          aria-label={`${current.label} options`}
          className="grid grid-cols-2 gap-2.5"
        >
          {OPTIONS[current.id].map((option) => {
            const checked = look[current.id] === option.id;
            return (
              <button
                key={option.id}
                type="button"
                role="radio"
                aria-checked={checked}
                onClick={() => onSelect(current.id, option.id)}
                className={`relative flex flex-col items-center gap-2 rounded-2xl bg-white px-2 py-3 text-center text-sm shadow-sm transition hover:-translate-y-0.5 ${
                  checked ? "ring-[3px] ring-[#2f7d47]" : "ring-1 ring-black/5"
                }`}
              >
                <span
                  aria-hidden="true"
                  className="h-11 w-11 rounded-full ring-1 ring-black/10"
                  style={{
                    background:
                      option.id === NONE
                        ? "linear-gradient(135deg, #fffdf8 46%, #ef6f5e 46%, #ef6f5e 54%, #fffdf8 54%)"
                        : option.color,
                  }}
                />
                <span className="leading-tight">{option.label}</span>
                {checked && (
                  <span
                    aria-hidden="true"
                    className="absolute top-1.5 right-1.5 grid h-5 w-5 place-items-center rounded-full bg-[#2f7d47] text-xs text-white"
                  >
                    ✓
                  </span>
                )}
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}
