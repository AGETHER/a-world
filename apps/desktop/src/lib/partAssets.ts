// Character Workshop (CHW-5): loads the authored part models and places them on a head.
//
// The `.glb` files are bundled into the app as inline data and parsed in memory with
// `GLTFLoader.parse`: there is no network request and no `fetch`, so the strict production
// CSP (`connect-src` without 'self') stays unchanged. A model that is missing or fails to
// parse is skipped, and the character falls back to the primitive shapes.

import * as THREE from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";

import {
  MATERIAL,
  REFERENCE_HEAD,
  SHADE_AMOUNT,
  SHARED_STYLE,
  VARIANT,
  modelName,
} from "./assetSpec";

/** Parsed models by name (`<category>-<style>`). Shared: never modify or dispose them. */
export type PartAssets = ReadonlyMap<string, THREE.Object3D>;

export const NO_ASSETS: PartAssets = new Map();

/** Marks meshes whose geometry belongs to the shared asset cache. */
export const SHARED_GEOMETRY = "sharedGeometry";

/** Parses one binary glTF. Rejects when the data is not a valid model. */
export function parseModel(data: ArrayBuffer): Promise<THREE.Object3D> {
  return new Promise((resolve, reject) => {
    new GLTFLoader().parse(
      data,
      "",
      (gltf) => resolve(gltf.scene),
      (error) => reject(error instanceof Error ? error : new Error(String(error))),
    );
  });
}

/** Decodes a `data:` URL produced by Vite's `?inline` import. */
export function decodeDataUrl(url: string): ArrayBuffer {
  const comma = url.indexOf(",");
  if (!url.startsWith("data:") || comma < 0 || !url.slice(0, comma).endsWith(";base64"))
    throw new Error("not a base64 data URL");
  const binary = atob(url.slice(comma + 1));
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes.buffer;
}

/** The model files, each in its own lazily loaded chunk. */
const MODEL_FILES = import.meta.glob<string>("../assets/models/*.glb", {
  query: "?inline",
  import: "default",
});

/** Loads every bundled model. Never rejects: a broken model is left out. */
export async function loadPartAssets(
  files: Record<string, () => Promise<string>> = MODEL_FILES,
): Promise<PartAssets> {
  const assets = new Map<string, THREE.Object3D>();
  await Promise.all(
    Object.entries(files).map(async ([path, load]) => {
      try {
        const name = path.replace(/^.*\//, "").replace(/\.glb$/, "");
        const scene = await parseModel(decodeDataUrl(await load()));
        const root = scene.getObjectByName(name);
        if (root) assets.set(name, root);
      } catch {
        // Fall back to the primitive shape for this part.
      }
    }),
  );
  return assets;
}

function darken(hex: string, amount: number): THREE.Color {
  return new THREE.Color(hex).multiplyScalar(1 - amount);
}

/** Head size the part is placed on. */
export interface HeadSize {
  w: number;
  h: number;
  d: number;
}

/** The colours applied to the recolourable materials of a part. */
export interface PartPaint {
  /** `main`, and `main-shade` derived from it. Left as authored when absent. */
  main?: string;
  /** `skin`. Left as authored when absent. */
  skin?: string;
  /** `skin-shade`. Left as authored when absent. */
  skinShade?: string;
}

/**
 * A copy of one variant of a model, coloured with `paint`, or `null` when the model or the
 * variant is not available. A head part is scaled to `head`; a body part (`head` null) keeps
 * the body frame. Geometry is shared with the cache; materials are copied, so
 * `disposeCharacter` may dispose them.
 */
export function placePart(
  assets: PartAssets,
  category: string,
  style: string,
  variant: string,
  paint: PartPaint,
  head: HeadSize | null,
): THREE.Group | null {
  const model = assets.get(modelName(category, style));
  const source = model?.getObjectByName(variant) ?? null;
  if (!source) return null;

  const part = source.clone(true);
  part.traverse((o) => {
    if (!(o instanceof THREE.Mesh)) return;
    const original = o.material as THREE.MeshStandardMaterial;
    const material = original.clone();
    if (paint.main !== undefined) {
      if (original.name === MATERIAL.main) material.color.set(paint.main);
      if (original.name === MATERIAL.mainShade)
        material.color.copy(darken(paint.main, SHADE_AMOUNT));
    }
    if (paint.skin !== undefined && original.name === MATERIAL.skin) material.color.set(paint.skin);
    if (paint.skinShade !== undefined && original.name === MATERIAL.skinShade)
      material.color.set(paint.skinShade);
    o.material = material;
    o.castShadow = true;
    o.receiveShadow = true;
    o.userData[SHARED_GEOMETRY] = true;
  });

  const group = new THREE.Group();
  if (head)
    group.scale.set(
      head.w / REFERENCE_HEAD.w,
      head.h / REFERENCE_HEAD.h,
      head.d / REFERENCE_HEAD.d,
    );
  group.add(part);
  group.userData = { source: "asset", model: modelName(category, style), variant };
  return group;
}

/** Frees the GPU resources of the cached models. Call once no character uses them. */
export function disposePartAssets(assets: PartAssets): void {
  for (const model of assets.values())
    model.traverse((o) => {
      if (o instanceof THREE.Mesh) {
        o.geometry.dispose();
        (o.material as THREE.Material).dispose();
      }
    });
}

export { SHARED_STYLE, VARIANT };
