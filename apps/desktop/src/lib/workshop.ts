// Character Workshop (CHW-1): catalogue of look options and the local edit state.
// Pure data and a pure reducer: no I/O, no API, no persistence. The 3D view and the
// customisation panel both read from here, so they never disagree about what is selected.

export const CATEGORIES = [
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

export type Look = Record<CategoryId, string>;

export const DEFAULT_LOOK: Look = {
  hair: "crop-cocoa",
  beard: NONE,
  clothing: "tee-green",
  dresses: NONE,
  shoes: "sneaker-white",
  accessories: NONE,
};

/** Resolve an option id; unknown ids fall back to the category's first option. */
export function optionFor(category: CategoryId, id: string): LookOption {
  const list = OPTIONS[category];
  return list.find((o) => o.id === id) ?? (list[0] as LookOption);
}

export interface WorkshopState {
  look: Look;
  /** Previous looks, newest last. */
  past: Look[];
}

export type WorkshopAction =
  { type: "select"; category: CategoryId; id: string } | { type: "undo" } | { type: "reset" };

export const HISTORY_LIMIT = 50;

export const initialWorkshop: WorkshopState = { look: DEFAULT_LOOK, past: [] };

function sameLook(a: Look, b: Look): boolean {
  return CATEGORIES.every(({ id }) => a[id] === b[id]);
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
    case "undo": {
      const previous = state.past.at(-1);
      if (!previous) return state;
      return { look: previous, past: state.past.slice(0, -1) };
    }
    case "reset":
      return push(state, DEFAULT_LOOK);
  }
}
