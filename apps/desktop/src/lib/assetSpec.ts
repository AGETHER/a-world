// Character Workshop (CHW-5): the contract between the model generator
// (`scripts/models.ts`) and the runtime loader (`lib/partAssets.ts`). Pure data, no three.js.
//
// Every model is a binary glTF (`.glb`) in `src/assets/models/<category>-<style>.glb`:
//   - The root node is named `<category>-<style>`.
//   - Its children are variant groups (`VARIANT`). Every model has `free`; hair also has
//     `under-hat`, the shape drawn when a cap or a beanie covers the head.
//   - Head parts (every category not in `BODY_FRAME`) use the head frame of the reference head
//     (`REFERENCE_HEAD`): the origin is the centre of the head, +y up, +z towards the face.
//     At runtime the model is scaled by the real head size over the reference head size.
//   - Body parts (`BODY_FRAME`) use the body frame of the regular body: feet on y = 0,
//     neck top at y = 2.07, +z forward. The body type scales them at runtime, as it does
//     the primitive parts.
//   - Arm rig (CHW-6): in the body-frame models that carry arm pieces (`skin-base`,
//     `clothing-*`, `dresses-*`) the pieces of one arm sit in the group `arm-left` and the
//     pieces of the other in `arm-right`. The groups stand for the character's own sides:
//     the character faces +z, so its left arm is at +x and its right arm at -x. The origin
//     of a group is the shoulder pivot (`ARM_PIVOT`), so the meshes inside are placed
//     relative to it and the whole arm turns at the shoulder.
//   - Materials named `main` take the part's colour (the option's own or the custom one),
//     `main-shade` a darker variant of it, `skin` the skin tone and `skin-shade` its shaded
//     variant. Any other material keeps its authored colour.
//   - No textures, no animation, no skin: plain meshes with standard materials.

export const REFERENCE_HEAD = { w: 1, h: 1, d: 0.9 } as const;

export const VARIANT = { free: "free", underHat: "under-hat" } as const;

/** The names of the arm groups: one per arm, in every model that carries arm pieces. */
export const ARM_GROUP = { left: "arm-left", right: "arm-right" } as const;

/** The shoulder pivot of each arm in the body frame: the origin of its arm group. */
export const ARM_PIVOT = {
  left: { x: 0.56, y: 1.85, z: 0 },
  right: { x: -0.56, y: 1.85, z: 0 },
} as const;

/**
 * Body parts whose shape does not depend on the option: one model for the category. The
 * body type only scales them, and the legs show trousers or bare skin (`main` is set to
 * the trouser or the skin colour).
 */
export const SHARED_STYLE = { body: "legs", skin: "base", face: "head" } as const;

export const MATERIAL = {
  main: "main",
  mainShade: "main-shade",
  skin: "skin",
  skinShade: "skin-shade",
} as const;

/** How much darker `main-shade` is than `main` (0 = same, 1 = black). */
export const SHADE_AMOUNT = 0.22;

/** Upper limits per model file, checked by the asset tests. */
export const ASSET_BUDGET = { maxBytes: 64 * 1024, maxTriangles: 4000 } as const;

/**
 * Every authored model. CHW-5a: hair and accessories. CHW-5b: the face, the face parts,
 * the beard, the body and the clothes. Options whose style is `none` have no model.
 */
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
  { category: "face", style: "head", variants: [VARIANT.free] },
  { category: "eyes", style: "dot", variants: [VARIANT.free] },
  { category: "eyes", style: "round", variants: [VARIANT.free] },
  { category: "eyes", style: "sleepy", variants: [VARIANT.free] },
  { category: "eyes", style: "big", variants: [VARIANT.free] },
  { category: "brows", style: "thin", variants: [VARIANT.free] },
  { category: "brows", style: "bold", variants: [VARIANT.free] },
  { category: "brows", style: "arched", variants: [VARIANT.free] },
  { category: "nose", style: "button", variants: [VARIANT.free] },
  { category: "nose", style: "block", variants: [VARIANT.free] },
  { category: "mouth", style: "smile", variants: [VARIANT.free] },
  { category: "mouth", style: "grin", variants: [VARIANT.free] },
  { category: "mouth", style: "flat", variants: [VARIANT.free] },
  { category: "mouth", style: "open", variants: [VARIANT.free] },
  { category: "beard", style: "stubble", variants: [VARIANT.free] },
  { category: "beard", style: "full", variants: [VARIANT.free] },
  { category: "beard", style: "goatee", variants: [VARIANT.free] },
  { category: "body", style: "legs", variants: [VARIANT.free] },
  { category: "skin", style: "base", variants: [VARIANT.free] },
  { category: "clothing", style: "tee", variants: [VARIANT.free] },
  { category: "clothing", style: "hoodie", variants: [VARIANT.free] },
  { category: "clothing", style: "overalls", variants: [VARIANT.free] },
  { category: "dresses", style: "aline", variants: [VARIANT.free] },
  { category: "dresses", style: "gown", variants: [VARIANT.free] },
  { category: "shoes", style: "sneaker", variants: [VARIANT.free] },
  { category: "shoes", style: "boot", variants: [VARIANT.free] },
  { category: "shoes", style: "slipper", variants: [VARIANT.free] },
] as const;

/** The categories drawn in the body frame; every other category uses the head frame. */
export const BODY_FRAME: readonly string[] = ["body", "skin", "clothing", "dresses", "shoes"];

export type ModelPart = (typeof MODEL_PARTS)[number];

export function modelName(category: string, style: string): string {
  return `${category}-${style}`;
}
