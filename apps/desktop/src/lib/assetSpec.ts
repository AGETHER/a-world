// Character Workshop (CHW-5): the contract between the model generator
// (`scripts/models.ts`) and the runtime loader (`lib/partAssets.ts`). Pure data, no three.js.
//
// Every model is a binary glTF (`.glb`) in `src/assets/models/<category>-<style>.glb`:
//   - The root node is named `<category>-<style>`.
//   - Its children are variant groups (`VARIANT`). Every model has `free`; hair also has
//     `under-hat`, the shape drawn when a cap or a beanie covers the head.
//   - Coordinates are in the head frame of the reference head (`REFERENCE_HEAD`): the origin
//     is the centre of the head, +y up, +z towards the face. At runtime the model is scaled
//     by the real head size over the reference head size.
//   - Materials named `main` take the part's colour (the option's own or the custom one),
//     `main-shade` a darker variant of it. Any other material keeps its authored colour.
//   - No textures, no animation, no skin: plain meshes with standard materials.

export const REFERENCE_HEAD = { w: 1, h: 1, d: 0.9 } as const;

export const VARIANT = { free: "free", underHat: "under-hat" } as const;

export const MATERIAL = { main: "main", mainShade: "main-shade" } as const;

/** How much darker `main-shade` is than `main` (0 = same, 1 = black). */
export const SHADE_AMOUNT = 0.22;

/** Upper limits per model file, checked by the asset tests. */
export const ASSET_BUDGET = { maxBytes: 64 * 1024, maxTriangles: 4000 } as const;

/** The models of CHW-5a: every hair style and every accessory. */
export const MODEL_PARTS = [
  { category: "hair", style: "crop", variants: [VARIANT.free, VARIANT.underHat] },
  { category: "hair", style: "puff", variants: [VARIANT.free, VARIANT.underHat] },
  { category: "hair", style: "bob", variants: [VARIANT.free, VARIANT.underHat] },
  { category: "hair", style: "spikes", variants: [VARIANT.free, VARIANT.underHat] },
  { category: "accessories", style: "glasses", variants: [VARIANT.free] },
  { category: "accessories", style: "cap", variants: [VARIANT.free] },
  { category: "accessories", style: "beanie", variants: [VARIANT.free] },
  { category: "accessories", style: "headphones", variants: [VARIANT.free] },
  { category: "accessories", style: "scarf", variants: [VARIANT.free] },
] as const;

export type ModelPart = (typeof MODEL_PARTS)[number];

export function modelName(category: string, style: string): string {
  return `${category}-${style}`;
}
