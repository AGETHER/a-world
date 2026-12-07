// Character Workshop (CHW-5a): generator for the authored hair and accessory models.
//
// Builds every model listed in `MODEL_PARTS` from plain three.js geometry and writes it as a
// binary glTF to `src/assets/models/<category>-<style>.glb`, following the contract in
// `src/lib/assetSpec.ts`. Original design: stylised, slightly blocky and soft, with a few
// faceted low-poly accents. The parts keep the silhouette and placement of the primitive
// character in `src/lib/characterModel.ts`, so they sit on the same head.
//
//   node scripts/models.ts           write all models
//   node scripts/models.ts --check   compare with the files on disk, exit 1 on a mismatch
//
// The output is deterministic: the same script always writes byte-identical files.

import * as THREE from "three";
import { GLTFExporter } from "three/examples/jsm/exporters/GLTFExporter.js";
import { RoundedBoxGeometry } from "three/examples/jsm/geometries/RoundedBoxGeometry.js";
import { mergeGeometries, mergeVertices } from "three/examples/jsm/utils/BufferGeometryUtils.js";

import { MATERIAL, MODEL_PARTS, SHADE_AMOUNT, VARIANT, modelName } from "../src/lib/assetSpec.ts";
import type { ModelPart } from "../src/lib/assetSpec.ts";

// --- Colours and materials -------------------------------------------------------------

/** The authored `main` colour: the colour of the part's default option in `workshop.ts`. */
const AUTHORED_COLOUR: Record<string, string> = {
  "hair-crop": "#6b4226",
  "hair-puff": "#ef6f5e",
  "hair-bob": "#6fcfae",
  "hair-spikes": "#7cb9e8",
  "accessories-glasses": "#2f2a28",
  "accessories-cap": "#4caf6a",
  "accessories-beanie": "#ef6f5e",
  "accessories-headphones": "#7cb9e8",
  "accessories-scarf": "#f2b632",
};

/** Materials that keep their authored colour at runtime. */
const ACCENT = {
  cream: { name: "accent-cream", color: "#fdfbf6" },
  white: { name: "accent-white", color: "#ffffff" },
  lens: { name: "lens", color: "#d6ecf5" },
} as const;

type Paint = "main" | "shade" | keyof typeof ACCENT;

/** A darker variant of a colour, the same formula as the runtime uses for `main-shade`. */
function darken(hex: string, amount: number): string {
  const value = hex.replace("#", "");
  const channels = [0, 2, 4].map((i) =>
    Math.round(parseInt(value.slice(i, i + 2), 16) * (1 - amount))
      .toString(16)
      .padStart(2, "0"),
  );
  return `#${channels.join("")}`;
}

/** One shared material per paint and model, so every model exports each material once. */
function palette(mainColour: string): (paint: Paint) => THREE.MeshStandardMaterial {
  const cache = new Map<Paint, THREE.MeshStandardMaterial>();
  return (paint) => {
    const cached = cache.get(paint);
    if (cached) return cached;
    let name: string;
    let color: string;
    if (paint === "main") {
      name = MATERIAL.main;
      color = mainColour;
    } else if (paint === "shade") {
      name = MATERIAL.mainShade;
      color = darken(mainColour, SHADE_AMOUNT);
    } else {
      name = ACCENT[paint].name;
      color = ACCENT[paint].color;
    }
    const material = new THREE.MeshStandardMaterial({ color, roughness: 0.65, metalness: 0 });
    material.name = name;
    if (paint === "lens") {
      material.transparent = true;
      material.opacity = 0.35;
      material.roughness = 0.2;
    }
    cache.set(paint, material);
    return material;
  };
}

// --- Geometry helpers ------------------------------------------------------------------

type Vec3 = readonly [number, number, number];

/** No textures, so no UVs: dropping them keeps the files small. */
function lean(geometry: THREE.BufferGeometry): THREE.BufferGeometry {
  geometry.deleteAttribute("uv");
  return geometry;
}

// Geometries of the model being built, by shape and size. Meshes of the same shape (left and
// right, or the same piece in both variants) share one geometry, which the exporter then
// writes only once. Reset for every model, so models never share data.
const shared = new Map<string, THREE.BufferGeometry>();

function reuse(key: string, make: () => THREE.BufferGeometry): THREE.BufferGeometry {
  let geometry = shared.get(key);
  if (!geometry) {
    geometry = make();
    shared.set(key, geometry);
  }
  return geometry;
}

/** A soft rounded box, the basic building block. `segments` 1 is chunky, 2 is smoother. */
function soft(w: number, h: number, d: number, radius: number, segments = 1): THREE.BufferGeometry {
  return reuse(`soft:${w}:${h}:${d}:${radius}:${segments}`, () =>
    mergeVertices(lean(new RoundedBoxGeometry(w, h, d, segments, radius))),
  );
}

/** A sharp box, for small details such as ribs and seams. */
function block(w: number, h: number, d: number, at: Vec3 = [0, 0, 0]): THREE.BufferGeometry {
  return lean(new THREE.BoxGeometry(w, h, d)).translate(...at);
}

/** A faceted gem-like blob (flat shaded icosahedron), used for curls, buns and pompoms. */
function gem(radius: number, detail: number): THREE.BufferGeometry {
  return reuse(`gem:${radius}:${detail}`, () => {
    const geometry = lean(new THREE.IcosahedronGeometry(radius, detail));
    geometry.computeVertexNormals();
    return geometry;
  });
}

/** A faceted cone with its base at the origin, pointing up +y. */
function spike(radius: number, height: number, sides: number): THREE.BufferGeometry {
  return reuse(`spike:${radius}:${height}:${sides}`, () => {
    const geometry = lean(new THREE.ConeGeometry(radius, height, sides, 1).toNonIndexed());
    geometry.translate(0, height / 2, 0);
    geometry.computeVertexNormals();
    return geometry;
  });
}

/** A cylinder lying along the x axis, for ear cups and caps. */
function disc(radius: number, depth: number, sides: number): THREE.BufferGeometry {
  return reuse(`disc:${radius}:${depth}:${sides}`, () =>
    lean(new THREE.CylinderGeometry(radius, radius, depth, sides, 1)).rotateZ(Math.PI / 2),
  );
}

function merged(parts: THREE.BufferGeometry[]): THREE.BufferGeometry {
  const geometry = mergeGeometries(parts);
  if (!geometry) throw new Error("could not merge geometries");
  return geometry;
}

function mesh(
  name: string,
  geometry: THREE.BufferGeometry,
  material: THREE.Material,
  at: Vec3 = [0, 0, 0],
  rot: Vec3 = [0, 0, 0],
  scale: Vec3 = [1, 1, 1],
): THREE.Mesh {
  const m = new THREE.Mesh(geometry, material);
  m.name = name;
  m.position.set(...at);
  m.rotation.set(...rot);
  m.scale.set(...scale);
  return m;
}

const SIDES = [
  ["left", -1],
  ["right", 1],
] as const;

// --- Reference head --------------------------------------------------------------------
// Head frame of the reference head (w=1, h=1, d=0.9): top of the head at y=+0.5, face
// plane at z=+0.45, sides at x=±0.5, ears at x=±0.5…0.62 around y=0.

const TOP = 0.5;
const FRONT = 0.45;

type Build = (
  variant: string,
  paint: (paint: Paint) => THREE.MeshStandardMaterial,
) => THREE.Object3D[];

// --- Hair ------------------------------------------------------------------------------

/** Short crop: a rounded top cap, a back, side panels and a swept fringe of chunky locks. */
const crop: Build = (variant, p) => {
  const parts: THREE.Object3D[] = [
    mesh("crop-back", soft(1.06, 0.6, 0.2, 0.07), p("main"), [0, 0.15, -0.36]),
    mesh("crop-nape", soft(1.0, 0.06, 0.22, 0.03), p("shade"), [0, -0.14, -0.36]),
    // Three locks, lower on the left, swept across the forehead.
    mesh(
      "crop-fringe-lock-left",
      soft(0.24, 0.16, 0.1, 0.045),
      p("main"),
      [-0.3, 0.41, FRONT],
      [0, 0, 0.25],
    ),
    mesh(
      "crop-fringe-lock-middle",
      soft(0.22, 0.14, 0.1, 0.045),
      p("main"),
      [-0.1, 0.43, FRONT],
      [0, 0, 0.2],
    ),
    mesh(
      "crop-fringe-lock-right",
      soft(0.16, 0.1, 0.09, 0.04),
      p("main"),
      [0.08, 0.45, FRONT - 0.01],
      [0, 0, 0.15],
    ),
  ];
  for (const [side, s] of SIDES) {
    parts.push(
      mesh(`crop-side-${side}`, soft(0.07, 0.34, 0.62, 0.03), p("main"), [s * 0.515, 0.29, -0.08]),
    );
    parts.push(
      mesh(`crop-sideburn-${side}`, soft(0.06, 0.16, 0.08, 0.025), p("main"), [
        s * 0.52,
        0.14,
        0.16,
      ]),
    );
  }
  if (variant === VARIANT.free) {
    parts.push(mesh("crop-top", soft(1.06, 0.22, 0.882, 0.09, 2), p("main"), [0, TOP + 0.05, 0]));
    parts.push(
      mesh(
        "crop-cowlick",
        spike(0.07, 0.16, 5),
        p("main"),
        [0.14, TOP + 0.14, -0.08],
        [0, 0, -0.45],
      ),
    );
  }
  return parts;
};

/** Puff: a big faceted cloud of curls; under a hat only a bun at the back stays visible. */
const puff: Build = (variant, p) => {
  if (variant === VARIANT.underHat) {
    return [
      // Reaches up to the hat band, so no skin shows between the hat and the hair.
      mesh("puff-back", soft(1.06, 0.62, 0.26, 0.08), p("main"), [0, 0.18, -0.36]),
      mesh("puff-bun", gem(0.22, 1), p("main"), [0, 0.16, -0.58], [0.3, 0.2, 0], [1, 0.9, 0.85]),
      mesh(
        "puff-bun-tie",
        lean(new THREE.TorusGeometry(0.14, 0.035, 5, 12)),
        p("cream"),
        [0, 0.16, -0.48],
      ),
    ];
  }
  const parts: THREE.Object3D[] = [
    mesh("puff-cloud", gem(0.56, 1), p("main"), [0, TOP + 0.2, -0.05], [0, 0.3, 0], [1, 0.78, 1]),
    mesh("puff-hairline", soft(1.04, 0.14, 0.92, 0.06), p("main"), [0, TOP - 0.02, 0]),
    mesh("puff-back", soft(1.04, 0.4, 0.22, 0.07), p("main"), [0, 0.22, -0.37]),
  ];
  // Curls around the cloud: the lower ones darker, for depth.
  const curls: readonly (readonly [number, number, number, Paint])[] = [
    [-0.42, 0.62, 0.12, "shade"],
    [0.42, 0.62, 0.12, "shade"],
    [-0.3, 0.68, -0.38, "shade"],
    [0.3, 0.68, -0.38, "shade"],
    [0, 0.64, -0.5, "shade"],
    [-0.22, 0.97, 0.1, "main"],
    [0.24, 0.95, -0.12, "main"],
  ];
  curls.forEach(([x, y, z, paint], i) => {
    parts.push(mesh(`puff-curl-${i + 1}`, gem(0.2, 0), p(paint), [x, y, z], [0.4 * i, 0.7 * i, 0]));
  });
  return parts;
};

/** Bob: a rounded top, straight sides and back with a darker hem, blunt bangs and a clip. */
const bob: Build = (variant, p) => {
  const parts: THREE.Object3D[] = [
    mesh("bob-back", soft(1.1, 0.98, 0.16, 0.07), p("main"), [0, -0.015, -0.405]),
    mesh("bob-hem-back", soft(1.12, 0.1, 0.2, 0.045), p("shade"), [0, -0.5, -0.405]),
    mesh(
      "bob-clip",
      soft(0.16, 0.05, 0.05, 0.02),
      p("cream"),
      [0.34, 0.37, FRONT + 0.08],
      [0, 0, -0.5],
    ),
  ];
  for (const [side, s] of SIDES) {
    parts.push(
      mesh(`bob-side-${side}`, soft(0.16, 0.98, 0.81, 0.07), p("main"), [s * 0.57, -0.015, -0.02]),
    );
    parts.push(
      mesh(`bob-hem-${side}`, soft(0.2, 0.1, 0.78, 0.045), p("shade"), [s * 0.58, -0.5, -0.02]),
    );
  }
  // Four blunt bangs, slightly uneven.
  [-0.375, -0.125, 0.125, 0.375].forEach((x, i) => {
    const h = i % 2 === 0 ? 0.17 : 0.15;
    parts.push(
      mesh(`bob-bang-${i + 1}`, soft(0.25, h, 0.1, 0.045), p("main"), [
        x,
        TOP + 0.005 - h / 2,
        FRONT + 0.03,
      ]),
    );
  });
  if (variant === VARIANT.free) {
    parts.push(mesh("bob-top", soft(1.1, 0.24, 0.9, 0.1, 2), p("main"), [0, TOP + 0.06, 0]));
  }
  return parts;
};

/** Spikes: a flat base with faceted spikes leaning outwards; under a hat only the base. */
const spikes: Build = (variant, p) => {
  const parts: THREE.Object3D[] = [
    mesh("spikes-base", soft(1.04, 0.14, 0.864, 0.05), p("main"), [0, TOP + 0.02, 0]),
  ];
  if (variant === VARIANT.free) {
    const layout: readonly (readonly [number, number, number, number, Paint])[] = [
      // x, z, radius, height, paint
      [-0.3, 0.2, 0.16, 0.42, "main"],
      [0, 0.25, 0.16, 0.46, "main"],
      [0.3, 0.2, 0.16, 0.42, "main"],
      [-0.2, -0.2, 0.16, 0.4, "shade"],
      [0.2, -0.2, 0.16, 0.4, "shade"],
      [-0.4, -0.02, 0.12, 0.3, "shade"],
      [0.4, -0.02, 0.12, 0.3, "shade"],
    ];
    layout.forEach(([x, z, r, h, paint], i) => {
      // Lean each spike away from the centre of the head, base sunk into the base block.
      // Euler order XZY: spin around the spike's own axis first, then tilt.
      const m = mesh(`spikes-spike-${i + 1}`, spike(r, h, 5), p(paint), [x, TOP + 0.04, z]);
      m.rotation.set(z * 0.7, 0.5 * i, -x * 0.7, "XZY");
      parts.push(m);
    });
  }
  return parts;
};

// --- Accessories -----------------------------------------------------------------------

/** Round glasses: chunky rims with tinted lenses, a bridge, hinges and arms to the ears. */
const glasses: Build = (_variant, p) => {
  const y = 0.05;
  const z = FRONT + 0.04;
  const parts: THREE.Object3D[] = [
    mesh("glasses-bridge", soft(0.14, 0.035, 0.035, 0.015), p("main"), [0, y + 0.03, z]),
  ];
  for (const [side, s] of SIDES) {
    parts.push(
      mesh(`glasses-rim-${side}`, lean(new THREE.TorusGeometry(0.15, 0.032, 6, 20)), p("main"), [
        s * 0.2,
        y,
        z,
      ]),
    );
    parts.push(
      mesh(`glasses-lens-${side}`, lean(new THREE.CircleGeometry(0.135, 20)), p("lens"), [
        s * 0.2,
        y,
        z - 0.005,
      ]),
    );
    parts.push(
      mesh(`glasses-hinge-${side}`, soft(0.16, 0.04, 0.04, 0.015), p("main"), [
        s * 0.43,
        y + 0.02,
        z,
      ]),
    );
    parts.push(
      mesh(`glasses-arm-${side}`, soft(0.03, 0.035, 0.4, 0.012), p("main"), [
        s * 0.52,
        y + 0.02,
        0.3,
      ]),
    );
  }
  return parts;
};

/** Cap: a domed crown with seams and a badge, a band, a brim towards +z and a white button. */
const cap: Build = (_variant, p) => [
  mesh("cap-crown", soft(1.08, 0.3, 0.9, 0.13, 2), p("main"), [0, TOP + 0.12, 0]),
  mesh("cap-band", soft(1.1, 0.06, 0.92, 0.03), p("shade"), [0, TOP - 0.01, 0]),
  mesh(
    "cap-seams",
    merged([block(0.02, 0.012, 0.62, [0, 0, 0]), block(0.8, 0.012, 0.02, [0, 0, 0])]),
    p("shade"),
    [0, TOP + 0.272, 0],
  ),
  mesh("cap-button", gem(0.065, 1), p("white"), [0, TOP + 0.28, 0]),
  mesh(
    "cap-badge",
    soft(0.11, 0.11, 0.04, 0.02),
    p("cream"),
    [0, TOP + 0.12, FRONT],
    [0, 0, Math.PI / 4],
  ),
  mesh("cap-brim", soft(0.9, 0.05, 0.45, 0.025), p("main"), [0, TOP, FRONT + 0.17], [0.1, 0, 0]),
  mesh(
    "cap-brim-under",
    soft(0.86, 0.02, 0.42, 0.01),
    p("shade"),
    [0, TOP - 0.03, FRONT + 0.175],
    [0.1, 0, 0],
  ),
];

/** Beanie: a soft knitted dome, a ribbed cream cuff and a faceted pompom. */
const beanie: Build = (_variant, p) => {
  const cuffW = 1.12;
  const cuffD = 0.936;
  const ribs: THREE.BufferGeometry[] = [];
  for (let i = -3; i <= 3; i++) {
    const x = i * 0.15;
    const z = i * 0.12;
    ribs.push(block(0.035, 0.12, 0.012, [x, 0, cuffD / 2 + 0.004]));
    ribs.push(block(0.035, 0.12, 0.012, [x, 0, -cuffD / 2 - 0.004]));
    ribs.push(block(0.012, 0.12, 0.035, [cuffW / 2 + 0.004, 0, z]));
    ribs.push(block(0.012, 0.12, 0.035, [-cuffW / 2 - 0.004, 0, z]));
  }
  return [
    mesh("beanie-body", soft(1.08, 0.36, 0.9, 0.15, 2), p("main"), [0, TOP + 0.14, 0]),
    mesh("beanie-fold", soft(1.1, 0.03, 0.92, 0.015), p("shade"), [0, TOP + 0.045, 0]),
    mesh("beanie-cuff", soft(cuffW, 0.14, cuffD, 0.05), p("cream"), [0, TOP - 0.04, 0]),
    mesh("beanie-cuff-ribs", merged(ribs), p("cream"), [0, TOP - 0.04, 0]),
    mesh("beanie-pompom", gem(0.15, 1), p("cream"), [0, TOP + 0.42, 0], [0.3, 0.5, 0]),
  ];
};

/** Headphones: a padded band over the top and round ear cups at the sides. */
const headphones: Build = (_variant, p) => {
  const parts: THREE.Object3D[] = [
    mesh(
      "headphones-band",
      lean(new THREE.TorusGeometry(0.6, 0.045, 6, 20, Math.PI)),
      p("main"),
      [0, 0.05, 0],
      [0, 0, 0],
      [1, 1, 1.4],
    ),
    mesh("headphones-cushion", soft(0.42, 0.06, 0.13, 0.03), p("shade"), [0, 0.6, 0]),
  ];
  for (const [side, s] of SIDES) {
    parts.push(
      mesh(`headphones-yoke-${side}`, soft(0.05, 0.16, 0.08, 0.02), p("main"), [s * 0.62, 0.2, 0]),
    );
    parts.push(mesh(`headphones-cup-${side}`, disc(0.18, 0.14, 12), p("main"), [s * 0.63, 0, 0]));
    parts.push(mesh(`headphones-pad-${side}`, disc(0.16, 0.06, 12), p("shade"), [s * 0.54, 0, 0]));
    parts.push(mesh(`headphones-cap-${side}`, disc(0.1, 0.03, 12), p("cream"), [s * 0.71, 0, 0]));
  }
  return parts;
};

/** Scarf: a chunky wrap around the neck, a knot and a striped tail with a fringe. */
const scarf: Build = (_variant, p) => {
  const neck = -TOP - 0.07;
  const tail = mesh(
    "scarf-tail",
    soft(0.2, 0.55, 0.08, 0.04),
    p("main"),
    [0.2, neck - 0.33, 0.3],
    [0, 0, 0.05],
  );
  tail.add(mesh("scarf-tail-stripe-1", soft(0.206, 0.045, 0.086, 0.04), p("cream"), [0, -0.05, 0]));
  tail.add(mesh("scarf-tail-stripe-2", soft(0.206, 0.045, 0.086, 0.04), p("cream"), [0, -0.14, 0]));
  tail.add(
    mesh(
      "scarf-tail-fringe",
      merged([-0.07, -0.023, 0.023, 0.07].map((x) => block(0.035, 0.07, 0.05, [x, 0, 0]))),
      p("shade"),
      [0, -0.3, 0],
    ),
  );
  return [
    mesh("scarf-wrap", soft(0.96, 0.2, 0.6, 0.08, 2), p("main"), [0, neck, 0]),
    mesh(
      "scarf-wrap-lower",
      soft(0.9, 0.12, 0.56, 0.05),
      p("shade"),
      [0, neck - 0.1, 0.01],
      [0, 0, 0.04],
    ),
    mesh(
      "scarf-knot",
      soft(0.2, 0.16, 0.1, 0.05),
      p("shade"),
      [0.2, neck - 0.03, 0.31],
      [0, 0, 0.2],
    ),
    tail,
  ];
};

const BUILDERS: Record<string, Build> = {
  "hair-crop": crop,
  "hair-puff": puff,
  "hair-bob": bob,
  "hair-spikes": spikes,
  "accessories-glasses": glasses,
  "accessories-cap": cap,
  "accessories-beanie": beanie,
  "accessories-headphones": headphones,
  "accessories-scarf": scarf,
};

// --- Building and export ---------------------------------------------------------------

/** Build one model: a root named `<category>-<style>` with one child group per variant. */
export function buildModel(part: ModelPart): THREE.Group {
  const name = modelName(part.category, part.style);
  const build = BUILDERS[name];
  const colour = AUTHORED_COLOUR[name];
  if (!build || !colour) throw new Error(`no model builder for ${name}`);
  const paint = palette(colour);
  shared.clear();
  const root = new THREE.Group();
  root.name = name;
  for (const variant of part.variants) {
    const group = new THREE.Group();
    group.name = variant;
    for (const child of build(variant, paint)) group.add(child);
    root.add(group);
  }
  return root;
}

/** Triangles drawn by a model, for the budget report. */
export function triangleCount(root: THREE.Object3D): number {
  let count = 0;
  root.traverse((o) => {
    if (o instanceof THREE.Mesh) {
      const geometry = o.geometry as THREE.BufferGeometry;
      count +=
        (geometry.index ? geometry.index.count : geometry.getAttribute("position").count) / 3;
    }
  });
  return count;
}

function base64(bytes: Uint8Array): string {
  let binary = "";
  for (let i = 0; i < bytes.length; i += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  }
  return btoa(binary);
}

/** Minimal `FileReader` for Node, which GLTFExporter needs to assemble the binary file. */
class BlobReader {
  result: ArrayBuffer | string | null = null;
  onloadend: (() => void) | null = null;

  readAsArrayBuffer(blob: Blob): void {
    void blob.arrayBuffer().then((buffer) => {
      this.result = buffer;
      this.onloadend?.();
    });
  }

  readAsDataURL(blob: Blob): void {
    void blob.arrayBuffer().then((buffer) => {
      const type = blob.type || "application/octet-stream";
      this.result = `data:${type};base64,${base64(new Uint8Array(buffer))}`;
      this.onloadend?.();
    });
  }
}

/** Export a model as a binary glTF (`.glb`). */
export async function exportModel(group: THREE.Group): Promise<ArrayBuffer> {
  const global = globalThis as unknown as { FileReader?: unknown };
  if (typeof global.FileReader === "undefined") global.FileReader = BlobReader;
  const result = await new GLTFExporter().parseAsync(group, { binary: true });
  if (!(result instanceof ArrayBuffer))
    throw new Error("GLTFExporter did not return a binary file");
  return result;
}

/** Every model, keyed by its file name `<category>-<style>.glb`. */
export async function buildAll(): Promise<Map<string, ArrayBuffer>> {
  const files = new Map<string, ArrayBuffer>();
  for (const part of MODEL_PARTS) {
    files.set(`${modelName(part.category, part.style)}.glb`, await exportModel(buildModel(part)));
  }
  return files;
}

// --- Command line ----------------------------------------------------------------------

// Node's own modules, typed by hand: the desktop app has no Node type definitions.
interface NodeFs {
  readFile(path: URL): Promise<Uint8Array>;
  writeFile(path: URL, data: Uint8Array): Promise<void>;
  mkdir(path: URL, options: { recursive: boolean }): Promise<unknown>;
}
interface NodeUrl {
  pathToFileURL(path: string): URL;
}
interface NodeProcess {
  argv: string[];
  exitCode?: number;
}

function nodeModule<T>(specifier: string): Promise<T> {
  return import(/* @vite-ignore */ specifier) as Promise<T>;
}

function sameBytes(a: Uint8Array, b: Uint8Array): boolean {
  return a.length === b.length && a.every((byte, i) => byte === b[i]);
}

async function main(proc: NodeProcess): Promise<void> {
  const fs = await nodeModule<NodeFs>("node:fs/promises");
  const dir = new URL("../src/assets/models/", import.meta.url);
  const check = proc.argv.includes("--check");
  const files = await buildAll();
  const mismatches: string[] = [];
  if (!check) await fs.mkdir(dir, { recursive: true });
  for (const part of MODEL_PARTS) {
    const file = `${modelName(part.category, part.style)}.glb`;
    const bytes = new Uint8Array(files.get(file) ?? new ArrayBuffer(0));
    const target = new URL(file, dir);
    if (check) {
      const onDisk = await fs.readFile(target).catch(() => null);
      if (!onDisk || !sameBytes(new Uint8Array(onDisk), bytes)) mismatches.push(file);
    } else {
      await fs.writeFile(target, bytes);
      const tris = triangleCount(buildModel(part));
      console.log(
        `${file.padEnd(28)} ${String(bytes.length).padStart(6)} bytes ${String(tris).padStart(5)} triangles`,
      );
    }
  }
  if (check && mismatches.length > 0) {
    console.error(`Models out of date (run \`pnpm models\`): ${mismatches.join(", ")}`);
    proc.exitCode = 1;
  } else if (check) {
    console.log(`All ${files.size} models are up to date.`);
  }
}

async function runIfMain(): Promise<void> {
  const proc = (globalThis as unknown as { process?: NodeProcess }).process;
  const script = proc?.argv[1];
  if (!proc || !script) return;
  const { pathToFileURL } = await nodeModule<NodeUrl>("node:url");
  if (import.meta.url === pathToFileURL(script).href) await main(proc);
}

void runIfMain();
