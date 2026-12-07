// Character Workshop (CHW-2): small drawings for the tab bar and for the option buttons.
// Pure SVG, no assets: the panel shows what a choice looks like before it is picked.

import type { ReactNode } from "react";

import { bodyShapeOf, faceShapeOf } from "../lib/characterModel";
import { NONE, type CategoryId, type LookOption } from "../lib/workshop";

const stroke = {
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.8,
  strokeLinecap: "round",
  strokeLinejoin: "round",
} as const;

const fill = { fill: "currentColor", stroke: "none" } as const;

/** The icon of each category, shown above its name in the tab bar. */
export const TAB_ICON: Record<CategoryId, ReactNode> = {
  body: (
    <g {...stroke}>
      <circle cx="12" cy="4.6" r="2.4" />
      <path d="M6.5 21v-5l1.8-6.5h7.4L17.5 16v5M10 21v-4.5M14 21v-4.5M8.3 9.5h7.4" />
    </g>
  ),
  face: (
    <g {...stroke}>
      <rect x="4.5" y="4.5" width="15" height="15" rx="4" />
      <path d="M9 11h.01M15 11h.01M9.5 15.5c1.5 1.2 3.5 1.2 5 0" />
    </g>
  ),
  eyes: (
    <g {...stroke}>
      <path d="M3 12s3.2-5 9-5 9 5 9 5-3.2 5-9 5-9-5-9-5Z" />
      <circle cx="12" cy="12" r="2.6" />
    </g>
  ),
  brows: (
    <g {...stroke}>
      <path d="M4 9c3-3 6-3 8-1.5 2-1.5 5-1.5 8 1.5" />
      <path d="M6 15h12" />
    </g>
  ),
  nose: (
    <g {...stroke}>
      <path d="M12 4v8.5c0 2-1.4 3.5-3 3.5h6" />
      <path d="M9.5 19.5h5" />
    </g>
  ),
  mouth: (
    <g {...stroke}>
      <path d="M4 9c4 4 12 4 16 0" />
      <path d="M7 16c3 2.5 7 2.5 10 0" />
    </g>
  ),
  skin: (
    <g {...stroke}>
      <path d="M12 3c4 4.5 6 7.2 6 9.5A6 6 0 0 1 6 12.5C6 10.2 8 7.5 12 3Z" />
      <path d="M9.5 13.5a2.6 2.6 0 0 0 2.5 2.6" />
    </g>
  ),
  hair: (
    <path
      {...stroke}
      d="M5 14c0-5 3-8 7-8s7 3 7 8M5 14c2-1 3-3 3-5m3 1c1-1 2-2 2-4m2 4c1 1 3 2 4 4"
    />
  ),
  beard: <path {...stroke} d="M6 8v4c0 4 3 7 6 7s6-3 6-7V8M9 13c1 1 2 1.3 3 1.3S15 14 15 13" />,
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

/** Categories whose options are drawn as a shape instead of a colour swatch. */
export const SHAPE_CATEGORIES: CategoryId[] = ["body", "face", "eyes", "brows", "nose", "mouth"];

export function isShapeCategory(category: CategoryId): boolean {
  return SHAPE_CATEGORIES.includes(category);
}

/** A crossed-out circle for the "none" choice of a shape category. */
function nothing(): ReactNode {
  return (
    <g {...stroke}>
      <circle cx="12" cy="12" r="7" strokeDasharray="3 3" opacity="0.6" />
      <path d="m7 17 10-10" />
    </g>
  );
}

function bodyArt(style: string): ReactNode {
  const shape = bodyShapeOf(style);
  // The preview exaggerates the differences a little, so the types stay readable at 26px.
  const w = 8 * shape.width;
  const h = 6.5 * shape.height;
  const x = 12 - w / 2;
  const y = 10;
  return (
    <g {...stroke}>
      <circle cx="12" cy="5.4" r={2.2 * shape.head} />
      <rect x={x} y={y} width={w} height={h} rx={1.6} />
      <path d={`M${x + 1} ${y + h} v4.4M${x + w - 1} ${y + h} v4.4`} />
    </g>
  );
}

function faceArt(style: string): ReactNode {
  const shape = faceShapeOf(style);
  // The preview exaggerates the differences a little, so the shapes stay readable at 22px.
  const w = 10 * (1 + (shape.w - 1) * 2.2);
  const h = 10 * (1 + (shape.h - 1) * 2.2);
  const x = 12 - w / 2;
  const y = 12 - h / 2;
  const rx = Math.min(w, h) * (shape.w > 1 ? 0.45 : 0.16);
  return (
    <g {...stroke}>
      <rect x={x} y={y} width={w} height={h} rx={rx} />
      <path d={`M${x + w * 0.3} ${y + h * 0.42}h.01M${x + w * 0.7} ${y + h * 0.42}h.01`} />
    </g>
  );
}

function eyesArt(style: string): ReactNode {
  if (style === "dot") {
    return (
      <g {...fill}>
        <circle cx="8.5" cy="12" r="1.4" />
        <circle cx="15.5" cy="12" r="1.4" />
      </g>
    );
  }
  if (style === "round") {
    return (
      <g {...stroke}>
        <circle cx="8.5" cy="12" r="2.6" />
        <circle cx="15.5" cy="12" r="2.6" />
      </g>
    );
  }
  if (style === "sleepy") {
    return (
      <g {...stroke}>
        <path d="M6 12.5c1.5-1.6 3.5-1.6 5 0" />
        <path d="M13 12.5c1.5-1.6 3.5-1.6 5 0" />
      </g>
    );
  }
  return (
    <g {...stroke}>
      <circle cx="8.5" cy="12" r="3.4" />
      <circle cx="15.5" cy="12" r="3.4" />
      <g {...fill}>
        <circle cx="8.5" cy="12" r="1.6" />
        <circle cx="15.5" cy="12" r="1.6" />
      </g>
    </g>
  );
}

function browsArt(style: string): ReactNode {
  if (style === "thin") {
    return (
      <g {...stroke}>
        <path d="M5.5 12c2-1.6 4-1.6 6-.4" />
        <path d="M12.5 11.6c2-1.2 4-1.2 6 .4" />
      </g>
    );
  }
  if (style === "bold") {
    return (
      <g {...stroke} strokeWidth="3.2">
        <path d="M5.5 12h6" />
        <path d="M12.5 12h6" />
      </g>
    );
  }
  return (
    <g {...stroke}>
      <path d="M5.5 13c2-3 4-3 6-1" />
      <path d="M12.5 12c2-2 4-2 6 1" />
    </g>
  );
}

function noseArt(style: string): ReactNode {
  if (style === "button") {
    return (
      <g {...stroke}>
        <circle cx="12" cy="13" r="2.2" />
        <path d="M12 4v6" />
      </g>
    );
  }
  return (
    <g {...stroke}>
      <rect x="9.6" y="10.4" width="4.8" height="4.4" rx="0.8" />
      <path d="M12 4v5" />
    </g>
  );
}

function mouthArt(style: string): ReactNode {
  if (style === "flat") {
    return (
      <g {...stroke}>
        <path d="M6.5 13h11" />
      </g>
    );
  }
  if (style === "open") {
    return (
      <g {...stroke}>
        <ellipse cx="12" cy="13" rx="3.4" ry="3" />
      </g>
    );
  }
  if (style === "grin") {
    return (
      <g {...stroke}>
        <path d="M4.5 10.5c4 6 11 6 15 0" />
        <path d="M7 14c3 3 7 3 10 0" opacity="0.5" />
      </g>
    );
  }
  return (
    <g {...stroke}>
      <path d="M6 10.5c3.5 4.5 8.5 4.5 12 0" />
    </g>
  );
}

/** The drawing of one option of a shape category. */
export function OptionArt({ option }: { option: LookOption }): ReactNode {
  if (option.style === NONE) return nothing();
  if (option.id.startsWith("body-")) return bodyArt(option.style);
  if (option.id.startsWith("face-")) return faceArt(option.style);
  if (option.id.startsWith("eyes-")) return eyesArt(option.style);
  if (option.id.startsWith("brows-")) return browsArt(option.style);
  if (option.id.startsWith("nose-")) return noseArt(option.style);
  return mouthArt(option.style);
}

/** A framed drawing of one option, used as the preview in the option list. */
export function OptionPreview({ option }: { option: LookOption }) {
  return (
    <span
      aria-hidden="true"
      className="grid h-9 w-9 place-items-center rounded-full bg-[#f7f2e8] text-ink ring-1 ring-black/10"
    >
      <svg viewBox="0 0 24 24" width="22" height="22">
        <OptionArt option={option} />
      </svg>
    </span>
  );
}
