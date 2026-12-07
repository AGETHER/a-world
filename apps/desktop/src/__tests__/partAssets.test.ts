import * as THREE from "three";
import { beforeAll, describe, expect, it, vi } from "vitest";

import { buildAll } from "../../scripts/models.ts";
import {
  ARM_GROUP,
  ARM_PIVOT,
  ASSET_BUDGET,
  MATERIAL,
  MODEL_PARTS,
  REFERENCE_HEAD,
  VARIANT,
  modelName,
} from "../lib/assetSpec";
import { PART_NAME, buildCharacter, disposeCharacter } from "../lib/characterModel";
import {
  NO_ASSETS,
  SHARED_GEOMETRY,
  decodeDataUrl,
  loadPartAssets,
  parseModel,
  type PartAssets,
} from "../lib/partAssets";
import { DEFAULT_LOOK, isColourCategory, optionFor, type Look } from "../lib/workshop";

const FILES = import.meta.glob<string>("../assets/models/*.glb", {
  query: "?inline",
  import: "default",
  eager: true,
});

function fileOf(name: string): ArrayBuffer | undefined {
  const url = FILES[`../assets/models/${name}.glb`];
  return url === undefined ? undefined : decodeDataUrl(url);
}

function triangles(root: THREE.Object3D): number {
  let count = 0;
  root.traverse((o) => {
    if (o instanceof THREE.Mesh) {
      const g = o.geometry as THREE.BufferGeometry;
      count += (g.index?.count ?? g.getAttribute("position").count) / 3;
    }
  });
  return count;
}

function materials(root: THREE.Object3D): THREE.MeshStandardMaterial[] {
  const found: THREE.MeshStandardMaterial[] = [];
  root.traverse((o) => {
    if (o instanceof THREE.Mesh) found.push(o.material as THREE.MeshStandardMaterial);
  });
  return found;
}

let assets: PartAssets = NO_ASSETS;
beforeAll(async () => {
  assets = await loadPartAssets();
});

describe("authored part models", () => {
  it("bundles one model per part of the asset spec, and nothing else", () => {
    const expected = MODEL_PARTS.map(
      (p) => `../assets/models/${modelName(p.category, p.style)}.glb`,
    );
    expect(Object.keys(FILES).sort()).toEqual(expected.sort());
    expect([...assets.keys()].sort()).toEqual(
      MODEL_PARTS.map((p) => modelName(p.category, p.style)).sort(),
    );
  });

  for (const part of MODEL_PARTS) {
    const name = modelName(part.category, part.style);

    it(`${name}: stays within the budget and follows the asset contract`, async () => {
      const data = fileOf(name);
      expect(data, name).toBeDefined();
      if (!data) return;
      expect(data.byteLength).toBeLessThanOrEqual(ASSET_BUDGET.maxBytes);

      const scene = await parseModel(data);
      const root = scene.getObjectByName(name);
      expect(root, "root node").toBeDefined();
      if (!root) return;
      expect(triangles(root)).toBeLessThanOrEqual(ASSET_BUDGET.maxTriangles);
      for (const variant of part.variants) {
        const group = root.getObjectByName(variant);
        expect(group, variant).toBeDefined();
        expect(triangles(group ?? new THREE.Group()), variant).toBeGreaterThan(0);
        // A part whose colour the user can change must have something to recolour.
        if (isColourCategory(part.category))
          expect(
            materials(group ?? new THREE.Group()).some((m) => m.name === MATERIAL.main),
            `${variant} has a ${MATERIAL.main} material`,
          ).toBe(true);
      }
      // No textures: every material is a plain coloured standard material.
      for (const m of materials(root)) {
        expect(m).toBeInstanceOf(THREE.MeshStandardMaterial);
        expect(m.map).toBeNull();
      }
    });
  }

  it("matches the output of the model generator byte for byte", async () => {
    const generated = await buildAll();
    expect([...generated.keys()].sort()).toEqual(
      Object.keys(FILES)
        .map((k) => k.replace(/^.*\//, ""))
        .sort(),
    );
    for (const [file, bytes] of generated) {
      const committed = fileOf(file.replace(/\.glb$/, ""));
      expect(committed, file).toBeDefined();
      expect(new Uint8Array(bytes), `${file} is out of date: run pnpm models`).toEqual(
        new Uint8Array(committed ?? new ArrayBuffer(0)),
      );
    }
  });
});

describe("loading part models", () => {
  it("skips a model that cannot be parsed and keeps the others", async () => {
    const good = FILES[`../assets/models/${modelName("hair", "crop")}.glb`] ?? "";
    const loaded = await loadPartAssets({
      "x/hair-crop.glb": () => Promise.resolve(good),
      "x/hair-bob.glb": () => Promise.resolve("data:model/gltf-binary;base64,AAAA"),
      "x/hair-puff.glb": () => Promise.reject(new Error("missing")),
    });
    expect([...loaded.keys()]).toEqual(["hair-crop"]);
  });

  it("only decodes base64 data URLs", () => {
    expect(new Uint8Array(decodeDataUrl("data:x;base64,AQID"))).toEqual(new Uint8Array([1, 2, 3]));
    expect(() => decodeDataUrl("https://example.com/a.glb")).toThrow();
    expect(() => decodeDataUrl("data:text/plain,abc")).toThrow();
  });
});

describe("the arm rig contract", () => {
  const ARM_MODELS = [
    "skin-base",
    "clothing-tee",
    "clothing-hoodie",
    "clothing-overalls",
    "dresses-aline",
    "dresses-gown",
  ];

  for (const name of ARM_MODELS) {
    it(`${name}: keeps every arm piece in an arm group at the shoulder pivot`, async () => {
      const data = fileOf(name);
      expect(data, name).toBeDefined();
      if (!data) return;
      const scene = await parseModel(data);
      const root = scene.getObjectByName(name);
      expect(root, "root node").toBeDefined();
      if (!root) return;

      const left = root.getObjectByName(ARM_GROUP.left);
      const right = root.getObjectByName(ARM_GROUP.right);
      expect(left, ARM_GROUP.left).toBeDefined();
      expect(right, ARM_GROUP.right).toBeDefined();
      if (!left || !right) return;

      // The origin of a group is the shoulder pivot of its arm.
      expect(left.position.toArray()).toEqual([
        ARM_PIVOT.left.x,
        ARM_PIVOT.left.y,
        ARM_PIVOT.left.z,
      ]);
      expect(right.position.toArray()).toEqual([
        ARM_PIVOT.right.x,
        ARM_PIVOT.right.y,
        ARM_PIVOT.right.z,
      ]);

      // The character faces +z, so its own left arm is at +x and its right arm at -x.
      for (const piece of left.children) {
        const world = new THREE.Vector3();
        piece.getWorldPosition(world);
        expect(world.x, `${name}: the left arm is at +x`).toBeGreaterThan(0);
      }
      for (const piece of right.children) {
        const world = new THREE.Vector3();
        piece.getWorldPosition(world);
        expect(world.x, `${name}: the right arm is at -x`).toBeLessThan(0);
      }
    });
  }

  it("leaves the models without arm pieces alone", () => {
    for (const name of ["body-legs", "shoes-sneaker", "hair-crop", "face-head"]) {
      const model = assets.get(name);
      expect(model?.getObjectByName(ARM_GROUP.left), name).toBeUndefined();
      expect(model?.getObjectByName(ARM_GROUP.right), name).toBeUndefined();
    }
  });
});

describe("character with authored parts", () => {
  const look = (patch: Partial<Look>): Look => ({ ...DEFAULT_LOOK, ...patch });

  function sourceOf(model: THREE.Object3D, category: keyof typeof PART_NAME) {
    return model.getObjectByName(PART_NAME[category])?.children[0]?.userData;
  }

  it("uses the authored hair and accessory and paints them in the part colour", () => {
    const model = buildCharacter(
      { ...look({ accessories: "glasses-ink" }), colours: { hair: "#123456" } },
      assets,
    );
    expect(sourceOf(model, "hair")).toMatchObject({ source: "asset", model: "hair-crop" });
    expect(sourceOf(model, "accessories")).toMatchObject({ source: "asset", variant: "free" });

    const hair = model.getObjectByName(PART_NAME.hair) as THREE.Object3D;
    const main = materials(hair).filter((m) => m.name === MATERIAL.main);
    expect(main.length).toBeGreaterThan(0);
    for (const m of main) expect(m.color.getHexString()).toBe("123456");
  });

  it("does not change the cached models when it colours a part", () => {
    buildCharacter({ ...DEFAULT_LOOK, colours: { hair: "#123456" } }, assets);
    const cached = assets.get("hair-crop") as THREE.Object3D;
    for (const m of materials(cached).filter((x) => x.name === MATERIAL.main))
      expect(m.color.getHexString()).not.toBe("123456");
  });

  it("draws the under-hat hair when a cap or a beanie is worn", () => {
    const model = buildCharacter(look({ hair: "puff-coral", accessories: "cap-green" }), assets);
    expect(sourceOf(model, "hair")).toMatchObject({ variant: VARIANT.underHat });
  });

  it("scales a part to the head of the chosen face shape", () => {
    const model = buildCharacter(look({ face: "face-long" }), assets);
    const placed = model.getObjectByName(PART_NAME.hair)?.children[0] as THREE.Object3D;
    expect(placed.scale.y).toBeCloseTo(1.12 / REFERENCE_HEAD.h);
    expect(placed.scale.x).toBeCloseTo(0.92 / REFERENCE_HEAD.w);
  });

  it("falls back to the primitive shapes without models", () => {
    const model = buildCharacter(look({ accessories: "cap-green" }));
    expect(sourceOf(model, "hair")?.source).toBeUndefined();
    expect(model.getObjectByName(PART_NAME.hair)?.children.length ?? 0).toBeGreaterThan(0);
  });

  it("keeps the shared geometry when a character is disposed", () => {
    const model = buildCharacter(DEFAULT_LOOK, assets);
    const shared: THREE.BufferGeometry[] = [];
    model.traverse((o) => {
      if (o instanceof THREE.Mesh && o.userData[SHARED_GEOMETRY]) shared.push(o.geometry);
    });
    expect(shared.length).toBeGreaterThan(0);
    const spies = shared.map((g) => vi.spyOn(g, "dispose"));
    disposeCharacter(model);
    for (const spy of spies) expect(spy).not.toHaveBeenCalled();
  });

  it("uses an authored model for every category of a full look", () => {
    const model = buildCharacter(
      look({ beard: "full-cocoa", brows: "brows-bold", nose: "nose-block" }),
      assets,
    );
    for (const category of Object.keys(PART_NAME) as (keyof typeof PART_NAME)[]) {
      if (category === "dresses" || category === "accessories") continue; // none / not worn
      expect(sourceOf(model, category)?.source, category).toBe("asset");
    }
    const dressed = buildCharacter(look({ dresses: "sun-dress" }), assets);
    expect(sourceOf(dressed, "dresses")?.source).toBe("asset");
  });

  it("paints the head, the neck and the hands in the skin tone", () => {
    const model = buildCharacter(look({ skin: "skin-espresso" }), assets);
    const tone = optionFor("skin", "skin-espresso").color.slice(1);
    for (const category of ["face", "skin"] as const) {
      const skin = materials(model.getObjectByName(PART_NAME[category]) as THREE.Object3D).filter(
        (m) => m.name === MATERIAL.skin,
      );
      expect(skin.length, category).toBeGreaterThan(0);
      for (const m of skin) expect(m.color.getHexString(), category).toBe(tone);
    }
  });

  it("shows bare legs under a dress and trousers otherwise", () => {
    const legColour = (l: Look) =>
      materials(buildCharacter(l, assets).getObjectByName(PART_NAME.body) as THREE.Object3D)
        .find((m) => m.name === MATERIAL.main)
        ?.color.getHexString();
    const tone = optionFor("skin", DEFAULT_LOOK.skin).color.slice(1);
    expect(legColour(look({ dresses: "sun-dress" }))).toBe(tone);
    expect(legColour(DEFAULT_LOOK)).not.toBe(tone);
  });

  it("keeps body parts in the body frame and scales head parts to the head", () => {
    const model = buildCharacter(look({ face: "face-long" }), assets);
    const legs = model.getObjectByName(PART_NAME.body)?.children[0] as THREE.Object3D;
    expect(legs.scale.toArray()).toEqual([1, 1, 1]);
    const eyes = model.getObjectByName(PART_NAME.eyes)?.children[0] as THREE.Object3D;
    expect(eyes.scale.y).toBeCloseTo(1.12 / REFERENCE_HEAD.h);
  });

  it("moves the mouth in front of a full beard", () => {
    const mouthZ = (l: Look) =>
      (buildCharacter(l, assets).getObjectByName(PART_NAME.mouth) as THREE.Object3D).position.z;
    expect(mouthZ(look({ beard: "full-cocoa" }))).toBeGreaterThan(mouthZ(DEFAULT_LOOK));
  });

  it("keeps every arm in one piece from the shoulder to the hand", () => {
    // Vertical extents of the meshes in a model's right arm group, in the body frame.
    const spans = (name: string): [number, number][] => {
      const model = assets.get(name) as THREE.Object3D;
      model.updateMatrixWorld(true);
      const found: [number, number][] = [];
      model.getObjectByName("arm-right")?.traverse((o) => {
        if (o instanceof THREE.Mesh) {
          const box = new THREE.Box3().setFromObject(o);
          found.push([box.min.y, box.max.y]);
        }
      });
      return found;
    };
    const hand = spans("skin-base");
    for (const name of [
      "clothing-tee",
      "clothing-hoodie",
      "clothing-overalls",
      "dresses-aline",
      "dresses-gown",
    ]) {
      const pieces = [...spans(name), ...hand].sort((a, b) => b[1] - a[1]);
      let reach = pieces[0]?.[1] ?? 0;
      expect(reach, `${name} starts at the shoulder`).toBeGreaterThan(1.8);
      for (const [low, high] of pieces) {
        expect(high, `${name}: gap above ${high.toFixed(2)}`).toBeGreaterThanOrEqual(reach - 0.005);
        reach = Math.min(reach, low);
      }
    }
  });
});
