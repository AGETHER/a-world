// Character Workshop (CHW-1, CHW-2, CHW-4): catalogue of look options and the local edit state.
// Pure data and a pure reducer: no I/O, no API (saving lives in `lookStore.ts`). The 3D view and the
// customisation panel both read from here, so they never disagree about what is selected.

import { normaliseHex } from "./colour";

export const CATEGORIES = [
  { id: "body", label: "Body" },
  { id: "face", label: "Face" },
  { id: "eyes", label: "Eyes" },
  { id: "brows", label: "Brows" },
  { id: "nose", label: "Nose" },
  { id: "mouth", label: "Mouth" },
  { id: "skin", label: "Skin" },
  { id: "hair", label: "Hair" },
  { id: "beard", label: "Beard" },
  { id: "clothing", label: "Clothing" },
  { id: "dresses", label: "Dresses" },
  { id: "shoes", label: "Shoes" },
  { id: "accessories", label: "Accessories" },
] as const;

export type CategoryId = (typeof CATEGORIES)[number]["id"];

/** One choice inside a category. `style` tells the 3D view which shape to build. */
export interface LookOption {
  id: string;
  label: string;
  style: string;
  /** Main colour as a CSS hex string, also used for the swatch in the panel. */
  color: string;
}

export const NONE = "none";

const none = (label: string): LookOption => ({ id: NONE, label, style: NONE, color: "#f4efe6" });

export const OPTIONS: Record<CategoryId, readonly LookOption[]> = {
  body: [
    { id: "body-slim", label: "Slim", style: "slim", color: "#7cb9e8" },
    { id: "body-regular", label: "Regular", style: "regular", color: "#6fcfae" },
    { id: "body-sturdy", label: "Sturdy", style: "sturdy", color: "#f2b632" },
    { id: "body-tall", label: "Tall", style: "tall", color: "#b0466f" },
    { id: "body-short", label: "Short", style: "short", color: "#ef6f5e" },
  ],
  face: [
    { id: "face-square", label: "Square", style: "square", color: "#7cb9e8" },
    { id: "face-round", label: "Round", style: "round", color: "#6fcfae" },
    { id: "face-long", label: "Long", style: "long", color: "#f2b632" },
  ],
  eyes: [
    { id: "eyes-dot", label: "Dot", style: "dot", color: "#2f2a28" },
    { id: "eyes-round", label: "Round", style: "round", color: "#2f2a28" },
    { id: "eyes-sleepy", label: "Sleepy", style: "sleepy", color: "#2f2a28" },
    { id: "eyes-big", label: "Big", style: "big", color: "#2f2a28" },
  ],
  brows: [
    none("No brows"),
    { id: "brows-thin", label: "Thin", style: "thin", color: "#2f2a28" },
    { id: "brows-bold", label: "Bold", style: "bold", color: "#2f2a28" },
    { id: "brows-arched", label: "Arched", style: "arched", color: "#2f2a28" },
  ],
  nose: [
    none("No nose"),
    { id: "nose-button", label: "Button", style: "button", color: "#e9b184" },
    { id: "nose-block", label: "Block", style: "block", color: "#e9b184" },
  ],
  mouth: [
    { id: "mouth-smile", label: "Smile", style: "smile", color: "#b5523b" },
    { id: "mouth-grin", label: "Grin", style: "grin", color: "#b5523b" },
    { id: "mouth-flat", label: "Flat", style: "flat", color: "#b5523b" },
    { id: "mouth-open", label: "Open", style: "open", color: "#8c3a2a" },
  ],
  skin: [
    { id: "skin-sand", label: "Sand", style: "sand", color: "#f5c9a0" },
    { id: "skin-cream", label: "Cream", style: "cream", color: "#f7ddc0" },
    { id: "skin-honey", label: "Honey", style: "honey", color: "#e8b183" },
    { id: "skin-bronze", label: "Bronze", style: "bronze", color: "#c98d5f" },
    { id: "skin-umber", label: "Umber", style: "umber", color: "#9a6242" },
    { id: "skin-cocoa", label: "Cocoa", style: "cocoa", color: "#6f4230" },
    { id: "skin-espresso", label: "Espresso", style: "espresso", color: "#4a2b20" },
  ],
  hair: [
    { id: "crop-cocoa", label: "Cocoa crop", style: "crop", color: "#6b4226" },
    { id: "crop-sun", label: "Sunny crop", style: "crop", color: "#f2b632" },
    { id: "puff-coral", label: "Coral puff", style: "puff", color: "#ef6f5e" },
    { id: "puff-ink", label: "Ink puff", style: "puff", color: "#2f2a28" },
    { id: "bob-mint", label: "Mint bob", style: "bob", color: "#6fcfae" },
    { id: "bob-berry", label: "Berry bob", style: "bob", color: "#b0466f" },
    { id: "spikes-sky", label: "Sky spikes", style: "spikes", color: "#7cb9e8" },
    none("Bald"),
  ],
  beard: [
    none("Clean shaven"),
    { id: "stubble-cocoa", label: "Cocoa stubble", style: "stubble", color: "#6b4226" },
    { id: "full-cocoa", label: "Cocoa beard", style: "full", color: "#6b4226" },
    { id: "full-ginger", label: "Ginger beard", style: "full", color: "#d9733b" },
    { id: "goatee-ink", label: "Ink goatee", style: "goatee", color: "#2f2a28" },
  ],
  clothing: [
    { id: "tee-green", label: "Leaf tee", style: "tee", color: "#4caf6a" },
    { id: "tee-coral", label: "Coral tee", style: "tee", color: "#ef6f5e" },
    { id: "hoodie-sky", label: "Sky hoodie", style: "hoodie", color: "#7cb9e8" },
    { id: "hoodie-sun", label: "Sunny hoodie", style: "hoodie", color: "#f2b632" },
    { id: "overalls-mint", label: "Mint overalls", style: "overalls", color: "#6fcfae" },
  ],
  dresses: [
    none("No dress"),
    { id: "sun-dress", label: "Sun dress", style: "aline", color: "#f2b632" },
    { id: "coral-dress", label: "Coral dress", style: "aline", color: "#ef6f5e" },
    { id: "mint-gown", label: "Mint gown", style: "gown", color: "#6fcfae" },
    { id: "sky-gown", label: "Sky gown", style: "gown", color: "#7cb9e8" },
  ],
  shoes: [
    { id: "sneaker-white", label: "White sneakers", style: "sneaker", color: "#fdfbf6" },
    { id: "sneaker-coral", label: "Coral sneakers", style: "sneaker", color: "#ef6f5e" },
    { id: "boot-cocoa", label: "Cocoa boots", style: "boot", color: "#6b4226" },
    { id: "boot-sky", label: "Sky boots", style: "boot", color: "#7cb9e8" },
    { id: "slipper-sun", label: "Sunny slippers", style: "slipper", color: "#f2b632" },
  ],
  accessories: [
    none("No accessory"),
    { id: "glasses-ink", label: "Round glasses", style: "glasses", color: "#2f2a28" },
    { id: "cap-green", label: "Leaf cap", style: "cap", color: "#4caf6a" },
    { id: "beanie-coral", label: "Coral beanie", style: "beanie", color: "#ef6f5e" },
    { id: "headphones-sky", label: "Sky headphones", style: "headphones", color: "#7cb9e8" },
    { id: "scarf-sun", label: "Sunny scarf", style: "scarf", color: "#f2b632" },
  ],
};

/** The categories whose main colour the user can change (CHW-4). */
export const COLOUR_CATEGORIES = [
  "hair",
  "beard",
  "clothing",
  "dresses",
  "shoes",
  "accessories",
] as const satisfies readonly CategoryId[];

export type ColourCategoryId = (typeof COLOUR_CATEGORIES)[number];

/** Custom colours as lowercase `#rrggbb`; a missing entry means the option's own colour. */
export type Colours = Partial<Record<ColourCategoryId, string>>;

export function isColourCategory(category: string): category is ColourCategoryId {
  return (COLOUR_CATEGORIES as readonly string[]).includes(category);
}

/** A curated palette shared by every colourable category. */
export const PALETTE = [
  { id: "ink", label: "Ink", hex: "#2f2a28" },
  { id: "cocoa", label: "Cocoa", hex: "#6b4226" },
  { id: "umber", label: "Umber", hex: "#9a6242" },
  { id: "ginger", label: "Ginger", hex: "#d9733b" },
  { id: "sand", label: "Sand", hex: "#e9b184" },
  { id: "sun", label: "Sun", hex: "#f2b632" },
  { id: "coral", label: "Coral", hex: "#ef6f5e" },
  { id: "berry", label: "Berry", hex: "#b0466f" },
  { id: "leaf", label: "Leaf", hex: "#4caf6a" },
  { id: "mint", label: "Mint", hex: "#6fcfae" },
  { id: "sky", label: "Sky", hex: "#7cb9e8" },
  { id: "cream", label: "Cream", hex: "#fdfbf6" },
] as const;

/** One option id per category, plus the custom colours. */
export type Look = Record<CategoryId, string> & { colours: Colours };

/** A tab of the customisation panel: one or more categories edited together. */
export interface PanelTab {
  id: string;
  label: string;
  /** The categories this tab edits. */
  parts: readonly CategoryId[];
}

/**
 * The tabs of the customisation panel. The look keeps one entry per category (body,
 * face, eyes, brows, nose, mouth, skin, ...), but the panel groups the face parts under
 * a single Face tab so the bar stays short enough for a small window.
 */
export const PANEL_TABS = [
  { id: "body", label: "Body", parts: ["body"] },
  { id: "face", label: "Face", parts: ["face", "eyes", "brows", "nose", "mouth"] },
  { id: "skin", label: "Skin", parts: ["skin"] },
  { id: "hair", label: "Hair", parts: ["hair"] },
  { id: "beard", label: "Beard", parts: ["beard"] },
  { id: "clothing", label: "Clothing", parts: ["clothing"] },
  { id: "dresses", label: "Dresses", parts: ["dresses"] },
  { id: "shoes", label: "Shoes", parts: ["shoes"] },
  { id: "accessories", label: "Accessories", parts: ["accessories"] },
] as const satisfies readonly PanelTab[];

export type PanelTabId = (typeof PANEL_TABS)[number]["id"];

/** The heading of a category inside a panel tab. */
export const PART_HEADING: Record<CategoryId, string> = {
  body: "Body",
  face: "Face shape",
  eyes: "Eyes",
  brows: "Brows",
  nose: "Nose",
  mouth: "Mouth",
  skin: "Skin",
  hair: "Hair",
  beard: "Beard",
  clothing: "Clothing",
  dresses: "Dresses",
  shoes: "Shoes",
  accessories: "Accessories",
};

export const DEFAULT_LOOK: Look = {
  body: "body-regular",
  face: "face-square",
  eyes: "eyes-round",
  brows: "brows-thin",
  nose: "nose-button",
  mouth: "mouth-smile",
  skin: "skin-sand",
  hair: "crop-cocoa",
  beard: NONE,
  clothing: "tee-green",
  dresses: NONE,
  shoes: "sneaker-white",
  accessories: NONE,
  colours: {},
};

/** Resolve an option id; unknown ids fall back to the category's first option. */
export function optionFor(category: CategoryId, id: string): LookOption {
  const list = OPTIONS[category];
  return list.find((o) => o.id === id) ?? (list[0] as LookOption);
}

/** The colour a category is drawn in: the custom colour, or the chosen option's own. */
export function colourOf(look: Look, category: ColourCategoryId): string {
  return look.colours[category] ?? optionFor(category, look[category]).color;
}

/**
 * A readable summary of the look: one "Category: option" line per category (CHW-9a). The
 * labels are plain text, never markup, so it can be shown as text or read out loud. It is
 * the fallback when the 3D preview cannot be drawn.
 */
export function describeLook(look: Look): string[] {
  return CATEGORIES.map(({ id }) => `${PART_HEADING[id]}: ${optionFor(id, look[id]).label}`);
}

export interface WorkshopState {
  look: Look;
  /** Previous looks, newest last. */
  past: Look[];
}

export type WorkshopAction =
  | { type: "select"; category: CategoryId; id: string }
  | { type: "setColour"; category: ColourCategoryId; hex: string }
  | { type: "clearColour"; category: ColourCategoryId }
  | { type: "undo" }
  | { type: "reset" };

export const HISTORY_LIMIT = 50;

export const initialWorkshop: WorkshopState = { look: DEFAULT_LOOK, past: [] };

export function sameLook(a: Look, b: Look): boolean {
  return (
    CATEGORIES.every(({ id }) => a[id] === b[id]) &&
    COLOUR_CATEGORIES.every((id) => a.colours[id] === b.colours[id])
  );
}

function push(state: WorkshopState, look: Look): WorkshopState {
  if (sameLook(state.look, look)) return state;
  return { look, past: [...state.past, state.look].slice(-HISTORY_LIMIT) };
}

export function workshopReducer(state: WorkshopState, action: WorkshopAction): WorkshopState {
  switch (action.type) {
    case "select": {
      if (!OPTIONS[action.category].some((o) => o.id === action.id)) return state;
      const look: Look = { ...state.look, [action.category]: action.id };
      // A dress is worn over the clothing and hides it; picking clothing takes the dress off.
      if (action.category === "clothing") look.dresses = NONE;
      return push(state, look);
    }
    case "setColour": {
      if (!isColourCategory(action.category)) return state;
      const hex = normaliseHex(action.hex);
      if (!hex) return state;
      return push(state, {
        ...state.look,
        colours: { ...state.look.colours, [action.category]: hex },
      });
    }
    case "clearColour": {
      if (state.look.colours[action.category] === undefined) return state;
      const colours: Colours = Object.fromEntries(
        Object.entries(state.look.colours).filter(([key]) => key !== action.category),
      );
      return push(state, { ...state.look, colours });
    }
    case "undo": {
      const previous = state.past.at(-1);
      if (!previous) return state;
      return { look: previous, past: state.past.slice(0, -1) };
    }
    case "reset":
      return push(state, DEFAULT_LOOK);
  }
}
