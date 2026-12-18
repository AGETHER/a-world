// Character Workshop (CHW-5): generator for the authored character models: hair and
// accessories (CHW-5a), the face, the face parts, the beard, the body and the clothes (CHW-5b).
//
// Builds every model listed in `MODEL_PARTS` from plain three.js geometry and writes it as a
// binary glTF to `src/assets/models/<category>-<style>.glb`, following the contract in
// `src/lib/assetSpec.ts`. Original design: stylised, slightly blocky and soft, with a few
// faceted low-poly accents. The parts keep the silhouette and placement of the primitive
// character in `src/lib/characterModel.ts`, so they sit on the same head and body.
//
//   node scripts/models.ts           write all models
//   node scripts/models.ts --check   compare with the files on disk, exit 1 on a mismatch
//
// The output is deterministic: the same script always writes byte-identical files.

import * as THREE from "three";
import { GLTFExporter } from "three/examples/jsm/exporters/GLTFExporter.js";
import { RoundedBoxGeometry } from "three/examples/jsm/geometries/RoundedBoxGeometry.js";
import { mergeGeometries, mergeVertices } from "three/examples/jsm/utils/BufferGeometryUtils.js";

import {
  ARM_GROUP,
  ARM_PIVOT,
  MATERIAL,
  MODEL_PARTS,
  SHADE_AMOUNT,
  VARIANT,
  modelName,
} from "../src/lib/assetSpec.ts";
import type { ModelPart } from "../src/lib/assetSpec.ts";

// --- Colours and materials -------------------------------------------------------------

/**
 * The authored `main` colour: the colour of the part's first option of that style in
 * `workshop.ts`. The legs use the trouser colour; the runtime sets the trouser or the skin
 * colour. Models without a `main` material (the face, eyes, brows, nose, mouth and the bare
 * skin) have no entry.
 */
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
  "beard-stubble": "#6b4226",
  "beard-full": "#6b4226",
  "beard-goatee": "#2f2a28",
  "body-legs": "#5b6b8c",
  "clothing-tee": "#4caf6a",
  "clothing-hoodie": "#7cb9e8",
  "clothing-overalls": "#6fcfae",
  "dresses-aline": "#f2b632",
  "dresses-gown": "#6fcfae",
  "shoes-sneaker": "#fdfbf6",
  "shoes-boot": "#6b4226",
  "shoes-slipper": "#f2b632",
};

/** The authored skin tone (the default skin option); the runtime sets the real one. */
const SKIN = "#f5c9a0";

/** Materials that keep their authored colour at runtime. */
const ACCENT = {
  cream: { name: "accent-cream", color: "#fdfbf6" },
  white: { name: "accent-white", color: "#ffffff" },
  lens: { name: "lens", color: "#d6ecf5" },
  ink: { name: "ink", color: "#2f2a28" },
  cheek: { name: "cheek", color: "#f29a9a" },
  lip: { name: "lip", color: "#b5523b" },
  mouthInside: { name: "mouth-inside", color: "#8c3a2a" },
  tongue: { name: "tongue", color: "#e88b8b" },
} as const;

type Paint = "main" | "shade" | "skin" | "skinShade" | keyof typeof ACCENT;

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

/**
 * One shared material per paint and model, so every model exports each material once. A model
 * without an authored colour has no `main` material.
 */
function palette(mainColour: string | undefined): (paint: Paint) => THREE.MeshStandardMaterial {
  const cache = new Map<Paint, THREE.MeshStandardMaterial>();
  return (paint) => {
    const cached = cache.get(paint);
    if (cached) return cached;
    let name: string;
    let color: string;
    if (paint === "main" || paint === "shade") {
      if (!mainColour) throw new Error(`no authored colour for the ${paint} material`);
      name = paint === "main" ? MATERIAL.main : MATERIAL.mainShade;
      color = paint === "main" ? mainColour : darken(mainColour, SHADE_AMOUNT);
    } else if (paint === "skin") {
      name = MATERIAL.skin;
      color = SKIN;
    } else if (paint === "skinShade") {
      name = MATERIAL.skinShade;
      color = darken(SKIN, 0.18);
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

/** A low-poly sphere, flattened with the mesh scale for eyes and buttons. */
function ball(radius: number, widthSegments = 12, heightSegments = 8): THREE.BufferGeometry {
  return reuse(`ball:${radius}:${widthSegments}:${heightSegments}`, () =>
    lean(new THREE.SphereGeometry(radius, widthSegments, heightSegments)),
  );
}

/** A faceted, flat shaded frustum centred on the origin along +y: skirts and hems. */
function flare(top: number, bottom: number, height: number, sides: number): THREE.BufferGeometry {
  return reuse(`flare:${top}:${bottom}:${height}:${sides}`, () => {
    const geometry = lean(
      new THREE.CylinderGeometry(
        top,
        bottom,
        height,
        sides,
        1,
        false,
        Math.PI / sides,
      ).toNonIndexed(),
    );
    geometry.computeVertexNormals();
    return geometry;
  });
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

/**
 * The sides of the body frame. The character faces +z, so its own left is +x and its own
 * right is -x, exactly like the `arm-left` and `arm-right` groups of the rig (CHW-6). The
 * head models keep `SIDES`, so their files stay byte-identical.
 */
const BODY_SIDES = [
  ["left", 1],
  ["right", -1],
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

// --- Face ------------------------------------------------------------------------------

/** The head itself: a soft skin block with shaded ears and rosy cheeks. */
const faceHead: Build = (_variant, p) => {
  const parts: THREE.Object3D[] = [mesh("face-head", soft(1, 1, 0.9, 0.08, 2), p("skin"))];
  for (const [side, s] of SIDES) {
    const ear = mesh(`face-ear-${side}`, soft(0.12, 0.22, 0.18, 0.04), p("skinShade"), [
      s * 0.56,
      0,
      0,
    ]);
    ear.add(
      mesh(`face-ear-inner-${side}`, soft(0.03, 0.12, 0.08, 0.012), p("skin"), [s * 0.06, 0, 0.01]),
    );
    parts.push(ear);
    parts.push(
      mesh(`face-cheek-${side}`, soft(0.14, 0.08, 0.02, 0.008), p("cheek"), [
        s * 0.32,
        -0.15,
        FRONT + 0.005,
      ]),
    );
  }
  return parts;
};

// The face parts sit on the face plane of the reference head.
const EYE_X = 0.2;
const EYE_Y = 0.05;

/** Dot eyes: soft ink squares with a tiny highlight. */
const eyesDot: Build = (_variant, p) => {
  const z = FRONT + 0.005;
  return SIDES.flatMap(([side, s]) => [
    mesh(`eyes-dot-${side}`, soft(0.1, 0.1, 0.02, 0.025), p("ink"), [s * EYE_X, EYE_Y, z]),
    mesh(`eyes-dot-glint-${side}`, soft(0.03, 0.03, 0.01, 0.005), p("white"), [
      s * EYE_X - 0.02,
      EYE_Y + 0.02,
      z + 0.012,
    ]),
  ]);
};

/** Round and big eyes: flattened ink balls with a large and a small highlight. */
function roundEyes(name: string, radius: number, glint: number): Build {
  return (_variant, p) => {
    const z = FRONT + 0.005;
    const front = z + radius * 0.3;
    return SIDES.flatMap(([side, s]) => [
      mesh(
        `${name}-${side}`,
        ball(radius),
        p("ink"),
        [s * EYE_X, EYE_Y, z],
        [0, 0, 0],
        [1, 1, 0.3],
      ),
      mesh(`${name}-glint-${side}`, soft(glint, glint * 1.1, 0.02, glint * 0.22), p("white"), [
        s * EYE_X - radius * 0.38,
        EYE_Y + radius * 0.45,
        front + 0.008,
      ]),
      mesh(
        `${name}-glint-small-${side}`,
        soft(glint * 0.45, glint * 0.45, 0.02, glint * 0.1),
        p("white"),
        [s * EYE_X + radius * 0.35, EYE_Y - radius * 0.35, front + 0.004],
      ),
    ]);
  };
}

/** Sleepy eyes: a closed lid line with a lash flick at the outer corner. */
const eyesSleepy: Build = (_variant, p) => {
  const z = FRONT + 0.005;
  return SIDES.flatMap(([side, s]) => [
    mesh(`eyes-sleepy-lid-${side}`, soft(0.17, 0.045, 0.02, 0.015), p("ink"), [
      s * EYE_X,
      EYE_Y - 0.03,
      z,
    ]),
    mesh(
      `eyes-sleepy-lash-${side}`,
      soft(0.06, 0.035, 0.02, 0.012),
      p("ink"),
      [s * (EYE_X + 0.085), EYE_Y - 0.015, z],
      [0, 0, s * 0.5],
    ),
  ]);
};

const BROW_Y = 0.24;

/** Thin brows: a slim bar that tapers towards the outer end. */
const browsThin: Build = (_variant, p) => {
  const z = FRONT + 0.01;
  return SIDES.flatMap(([side, s]) => [
    mesh(
      `brows-thin-${side}`,
      soft(0.13, 0.03, 0.02, 0.01),
      p("ink"),
      [s * (EYE_X - 0.025), BROW_Y, z],
      [0, 0, s * 0.06],
    ),
    mesh(
      `brows-thin-tail-${side}`,
      soft(0.07, 0.022, 0.02, 0.008),
      p("ink"),
      [s * (EYE_X + 0.06), BROW_Y + 0.005, z],
      [0, 0, -s * 0.12],
    ),
  ]);
};

/** Bold brows: chunky bevelled blocks, a little thicker at the inner end. */
const browsBold: Build = (_variant, p) => {
  const z = FRONT + 0.01;
  return SIDES.flatMap(([side, s]) => [
    mesh(`brows-bold-${side}`, soft(0.2, 0.06, 0.025, 0.02), p("ink"), [s * EYE_X, BROW_Y, z]),
    mesh(`brows-bold-head-${side}`, soft(0.07, 0.08, 0.025, 0.02), p("ink"), [
      s * (EYE_X - 0.065),
      BROW_Y - 0.005,
      z + 0.002,
    ]),
  ]);
};

/** Arched brows: faceted half rings. */
const browsArched: Build = (_variant, p) => {
  const z = FRONT + 0.01;
  const arch = reuse("arch", () => lean(new THREE.TorusGeometry(0.11, 0.024, 4, 8, Math.PI)));
  return SIDES.map(([side, s]) =>
    mesh(
      `brows-arched-${side}`,
      arch,
      p("ink"),
      [s * EYE_X, BROW_Y - 0.06, z],
      [0, 0, 0],
      [1, 1, 0.6],
    ),
  );
};

const NOSE_Y = -0.12;

/** Button nose: a small faceted ball. */
const noseButton: Build = (_variant, p) => [
  mesh("nose-button", gem(0.055, 1), p("skinShade"), [0, NOSE_Y, FRONT + 0.01]),
];

/** Block nose: a bevelled block with a short bridge above it. */
const noseBlock: Build = (_variant, p) => [
  mesh("nose-block", soft(0.09, 0.08, 0.06, 0.015), p("skinShade"), [0, NOSE_Y, FRONT + 0.01]),
  mesh("nose-block-bridge", soft(0.05, 0.08, 0.03, 0.012), p("skinShade"), [
    0,
    NOSE_Y + 0.07,
    FRONT + 0.005,
  ]),
];

const MOUTH_Y = -0.25;
const MOUTH_Z = FRONT + 0.012;

/** Smile: a lip bar with upturned corners. */
const mouthSmile: Build = (_variant, p) => [
  mesh("mouth-smile", soft(0.16, 0.05, 0.02, 0.015), p("lip"), [0, MOUTH_Y, MOUTH_Z]),
  ...SIDES.map(([side, s]) =>
    mesh(
      `mouth-smile-corner-${side}`,
      soft(0.07, 0.045, 0.02, 0.015),
      p("lip"),
      [s * 0.095, MOUTH_Y + 0.014, MOUTH_Z],
      [0, 0, s * 0.45],
    ),
  ),
];

/** Grin: a wide lip shape with a row of teeth and a dark gap below. */
const mouthGrin: Build = (_variant, p) => [
  mesh("mouth-grin", soft(0.34, 0.08, 0.02, 0.025), p("lip"), [0, MOUTH_Y, MOUTH_Z]),
  mesh("mouth-grin-inside", soft(0.28, 0.026, 0.02, 0.008), p("mouthInside"), [
    0,
    MOUTH_Y - 0.008,
    MOUTH_Z + 0.004,
  ]),
  mesh("mouth-grin-teeth", soft(0.3, 0.03, 0.02, 0.008), p("cream"), [0, -0.22, MOUTH_Z + 0.005]),
];

/** Flat: a short level bar with tiny rounded ends. */
const mouthFlat: Build = (_variant, p) => [
  mesh("mouth-flat", soft(0.22, 0.035, 0.02, 0.012), p("lip"), [0, MOUTH_Y, MOUTH_Z]),
];

/** Open: a rounded dark opening with upper teeth and a tongue. */
const mouthOpen: Build = (_variant, p) => [
  mesh("mouth-open", soft(0.18, 0.14, 0.02, 0.04), p("mouthInside"), [0, MOUTH_Y, MOUTH_Z]),
  mesh("mouth-open-teeth", soft(0.12, 0.025, 0.02, 0.008), p("cream"), [
    0,
    MOUTH_Y + 0.05,
    MOUTH_Z + 0.004,
  ]),
  mesh("mouth-open-tongue", soft(0.1, 0.05, 0.02, 0.02), p("tongue"), [
    0,
    MOUTH_Y - 0.04,
    MOUTH_Z + 0.005,
  ]),
];

// --- Beard -----------------------------------------------------------------------------

const BEARD_Z = FRONT + 0.025;

/** Stubble: a sheer patch over the jaw. */
const beardStubble: Build = (_variant, p) => {
  const sheer = p("main");
  sheer.transparent = true;
  sheer.opacity = 0.35;
  return [mesh("beard-stubble", soft(0.9, 0.3, 0.02, 0.01), sheer, [0, -0.33, BEARD_Z - 0.015])];
};

/** Full beard: a chunky jaw block with sides, a chin, a moustache and a few darker grooves. */
const beardFull: Build = (_variant, p) => {
  const front = BEARD_Z + 0.07;
  const grooves = [-0.32, -0.16, 0.16, 0.32].map((x, i) =>
    block(0.025, i % 2 === 0 ? 0.18 : 0.24, 0.012, [x, 0, 0]),
  );
  const parts: THREE.Object3D[] = [
    mesh("beard-full-jaw", soft(1.02, 0.42, 0.14, 0.05, 2), p("main"), [0, -0.36, BEARD_Z]),
    mesh("beard-full-chin", soft(0.6, 0.22, 0.14, 0.06), p("main"), [0, -0.62, BEARD_Z - 0.02]),
    mesh(
      "beard-full-tip",
      gem(0.1, 0),
      p("shade"),
      [0, -0.7, BEARD_Z],
      [0.3, 0.4, 0],
      [1.4, 0.8, 0.7],
    ),
    mesh("beard-full-grooves", merged(grooves), p("shade"), [0, -0.46, front + 0.004]),
    mesh("beard-full-moustache", soft(0.4, 0.07, 0.05, 0.025), p("shade"), [
      0,
      -0.14,
      front - 0.01,
    ]),
  ];
  for (const [side, s] of SIDES) {
    parts.push(
      mesh(`beard-full-side-${side}`, soft(0.12, 0.55, 0.81, 0.04), p("main"), [s * 0.5, -0.2, 0]),
    );
  }
  return parts;
};

/** Goatee: a chin block with a faceted tip and a moustache with drooping ends. */
const beardGoatee: Build = (_variant, p) => [
  mesh("beard-goatee", soft(0.3, 0.26, 0.12, 0.04), p("main"), [0, -0.44, BEARD_Z]),
  mesh(
    "beard-goatee-tip",
    gem(0.07, 0),
    p("shade"),
    [0, -0.58, BEARD_Z],
    [0.4, 0.2, 0],
    [1.3, 1, 0.8],
  ),
  mesh("beard-goatee-moustache", soft(0.4, 0.06, 0.06, 0.025), p("main"), [0, -0.18, BEARD_Z]),
  ...SIDES.map(([side, s]) =>
    mesh(
      `beard-goatee-moustache-end-${side}`,
      soft(0.05, 0.08, 0.05, 0.02),
      p("shade"),
      [s * 0.19, -0.215, BEARD_Z],
      [0, 0, s * 0.3],
    ),
  ),
];

// --- Body and clothes ------------------------------------------------------------------
// Body frame of the regular body: feet at y=0, neck top at y=2.07, +z forward.

const LEG_X = 0.18;
const ARM_X = 0.56;
const TORSO_Y = 1.45;

/**
 * The arm group of one side (CHW-6). Its origin is the shoulder pivot, so the pieces inside
 * are placed relative to the pivot and the whole arm turns at the shoulder.
 */
function arm(side: "left" | "right", pieces: THREE.Object3D[]): THREE.Group {
  const pivot = ARM_PIVOT[side];
  const group = new THREE.Group();
  group.name = ARM_GROUP[side];
  group.position.set(pivot.x, pivot.y, pivot.z);
  for (const piece of pieces) {
    piece.position.set(
      piece.position.x - pivot.x,
      piece.position.y - pivot.y,
      piece.position.z - pivot.z,
    );
    group.add(piece);
  }
  return group;
}

/** Legs: two soft blocks; `main` is the trouser or the skin colour. */
const bodyLegs: Build = (_variant, p) =>
  SIDES.map(([side, s]) =>
    mesh(`body-leg-${side}`, soft(0.3, 0.8, 0.34, 0.06), p("main"), [s * LEG_X, 0.55, 0]),
  );

/** Bare skin outside the head: the neck in the shaded tone and the hands with thumbs. */
const skinBase: Build = (_variant, p) => {
  const parts: THREE.Object3D[] = [
    // The neck reaches into the head, so the breathing never opens a gap between the two.
    mesh("skin-neck", soft(0.3, 0.2, 0.3, 0.03), p("skinShade"), [0, 2.0, 0]),
  ];
  for (const [side, s] of BODY_SIDES) {
    parts.push(
      arm(side, [
        mesh(`skin-hand-${side}`, soft(0.22, 0.22, 0.22, 0.06), p("skin"), [s * 0.62, 0.92, 0]),
        mesh(`skin-thumb-${side}`, soft(0.06, 0.1, 0.08, 0.025), p("skin"), [
          s * 0.505,
          0.95,
          0.06,
        ]),
      ]),
    );
  }
  return parts;
};

/** A neckline trim: a thin frame around the neck at the top of the torso. */
function neckline(): THREE.BufferGeometry {
  return merged([
    block(0.42, 0.03, 0.05, [0, 0, 0.185]),
    block(0.42, 0.03, 0.05, [0, 0, -0.185]),
    block(0.05, 0.03, 0.32, [0.185, 0, 0]),
    block(0.05, 0.03, 0.32, [-0.185, 0, 0]),
  ]);
}

/** The torso shared by the tee, the hoodie and the overalls. */
function torso(name: string, paint: THREE.Material): THREE.Mesh {
  return mesh(name, soft(0.86, 0.95, 0.5, 0.06, 2), paint, [0, TORSO_Y, 0]);
}

/** Tee: short sleeves with cuffs, bare forearms, a neckline and a hem band. */
const tee: Build = (_variant, p) => {
  const parts: THREE.Object3D[] = [
    torso("tee-body", p("main")),
    mesh("tee-hem", soft(0.88, 0.06, 0.52, 0.025), p("shade"), [0, 1.0, 0]),
    mesh("tee-collar", neckline(), p("shade"), [0, 1.935, 0]),
  ];
  for (const [side, s] of BODY_SIDES) {
    parts.push(
      arm(side, [
        mesh(`tee-sleeve-${side}`, soft(0.24, 0.35, 0.3, 0.05), p("main"), [s * ARM_X, 1.675, 0]),
        mesh(`tee-cuff-${side}`, soft(0.26, 0.05, 0.32, 0.02), p("shade"), [s * ARM_X, 1.52, 0]),
        // Short sleeves: the bare forearm below them.
        // From just under the cuff down onto the hand, so a raised arm shows no gap.
        mesh(`tee-forearm-${side}`, soft(0.2, 0.52, 0.24, 0.05), p("skin"), [s * 0.6, 1.26, 0]),
      ]),
    );
  }
  return parts;
};

/** Hoodie: long sleeves with cuffs, a hood behind the neck, a pocket and drawstrings. */
const hoodie: Build = (_variant, p) => {
  const parts: THREE.Object3D[] = [
    torso("hoodie-body", p("main")),
    mesh("hoodie-hem", soft(0.88, 0.08, 0.52, 0.03), p("shade"), [0, 1.0, 0]),
    mesh("hoodie-collar", neckline(), p("shade"), [0, 1.935, 0]),
    mesh("hoodie-hood", soft(0.7, 0.3, 0.3, 0.08, 2), p("main"), [0, 1.92, -0.22]),
    mesh("hoodie-hood-lining", soft(0.5, 0.18, 0.02, 0.01), p("shade"), [0, 1.97, -0.065]),
    mesh("hoodie-pocket", soft(0.44, 0.2, 0.03, 0.02), p("shade"), [0, 1.25, 0.255]),
    mesh("hoodie-pocket-seam", soft(0.36, 0.02, 0.01, 0.005), p("main"), [0, 1.33, 0.272]),
  ];
  for (const [side, s] of BODY_SIDES) {
    parts.push(
      arm(side, [
        // Long sleeves reach down onto the hand, so a raised arm shows no gap.
        mesh(`hoodie-sleeve-${side}`, soft(0.24, 0.85, 0.3, 0.05), p("main"), [
          s * ARM_X,
          1.425,
          0,
        ]),
        mesh(`hoodie-cuff-${side}`, soft(0.26, 0.07, 0.32, 0.025), p("shade"), [
          s * ARM_X,
          1.035,
          0,
        ]),
      ]),
    );
    // The drawstrings hang on the chest, so they stay with the torso.
    parts.push(
      mesh(`hoodie-drawstring-${side}`, soft(0.025, 0.2, 0.025, 0.01), p("cream"), [
        s * 0.08,
        1.8,
        0.262,
      ]),
    );
    parts.push(mesh(`hoodie-aglet-${side}`, gem(0.025, 0), p("cream"), [s * 0.08, 1.69, 0.265]));
  }
  return parts;
};

/** Overalls: a cream shirt, a bib with straps and buttons, and trouser legs with turn-ups. */
const overalls: Build = (_variant, p) => {
  const parts: THREE.Object3D[] = [
    torso("overalls-body", p("main")),
    mesh("overalls-shirt", soft(0.88, 0.4, 0.52, 0.05), p("cream"), [0, 1.75, 0]),
    mesh("overalls-bib", soft(0.5, 0.3, 0.03, 0.02), p("main"), [0, 1.68, 0.262]),
    mesh("overalls-bib-pocket", soft(0.22, 0.12, 0.02, 0.01), p("shade"), [0, 1.66, 0.28]),
  ];
  for (const [side, s] of BODY_SIDES) {
    parts.push(
      mesh(`overalls-strap-${side}`, soft(0.12, 0.42, 0.02, 0.008), p("main"), [
        s * 0.25,
        1.75,
        0.27,
      ]),
    );
    parts.push(
      mesh(`overalls-strap-back-${side}`, soft(0.12, 0.42, 0.02, 0.008), p("main"), [
        s * 0.2,
        1.75,
        -0.27,
      ]),
    );
    parts.push(
      mesh(
        `overalls-button-${side}`,
        ball(0.035, 8, 6),
        p("cream"),
        [s * 0.25, 1.82, 0.285],
        [0, 0, 0],
        [1, 1, 0.5],
      ),
    );
    parts.push(
      arm(side, [
        mesh(`overalls-sleeve-${side}`, soft(0.24, 0.85, 0.3, 0.05), p("cream"), [
          s * ARM_X,
          1.425,
          0,
        ]),
      ]),
    );
    parts.push(
      mesh(`overalls-leg-${side}`, soft(0.3, 0.8, 0.36, 0.06), p("main"), [s * LEG_X, 0.55, 0]),
    );
    parts.push(
      mesh(`overalls-turnup-${side}`, soft(0.32, 0.08, 0.38, 0.03), p("shade"), [
        s * LEG_X,
        0.19,
        0,
      ]),
    );
  }
  return parts;
};

/** The bodice, the puffed sleeves and the bare arms shared by both dresses. */
function bodice(name: string, p: (paint: Paint) => THREE.MeshStandardMaterial): THREE.Object3D[] {
  const parts: THREE.Object3D[] = [
    mesh(`${name}-bodice`, soft(0.86, 0.6, 0.5, 0.06, 2), p("main"), [0, 1.62, 0]),
    mesh(`${name}-neckline`, neckline(), p("shade"), [0, 1.935, 0]),
  ];
  for (const [side, s] of BODY_SIDES) {
    parts.push(
      arm(side, [
        mesh(`${name}-sleeve-${side}`, soft(0.24, 0.3, 0.3, 0.08, 2), p("main"), [
          s * ARM_X,
          1.7,
          0,
        ]),
        mesh(`${name}-sleeve-trim-${side}`, soft(0.25, 0.04, 0.31, 0.015), p("shade"), [
          s * ARM_X,
          1.57,
          0,
        ]),
        mesh(`${name}-arm-${side}`, soft(0.2, 0.57, 0.24, 0.05), p("skin"), [s * 0.6, 1.285, 0]),
      ]),
    );
  }
  return parts;
}

/** The waist of both dresses, where the skirt begins. */
const WAIST = 1.32;
/** Both skirts are flattened front to back, as in the primitive dress. */
const SKIRT_DEPTH: Vec3 = [1, 1, 0.75];

/** A-line dress: a faceted flared skirt with a hem band and a cream sash with a bow. */
const aline: Build = (_variant, p) => {
  const h = 0.75;
  const bottom = WAIST - h;
  return [
    ...bodice("aline", p),
    mesh(
      "aline-skirt",
      flare(0.42, 0.62, h, 10),
      p("main"),
      [0, WAIST - h / 2, 0],
      [0, 0, 0],
      SKIRT_DEPTH,
    ),
    mesh(
      "aline-hem",
      flare(0.62, 0.64, 0.06, 10),
      p("shade"),
      [0, bottom + 0.03, 0],
      [0, 0, 0],
      [1, 1, 0.76],
    ),
    mesh("aline-sash", soft(0.88, 0.08, 0.52, 0.03), p("cream"), [0, 1.33, 0]),
    mesh("aline-bow-knot", soft(0.06, 0.07, 0.04, 0.02), p("cream"), [-0.22, 1.33, 0.275]),
    ...SIDES.map(([side, s]) =>
      mesh(
        `aline-bow-loop-${side}`,
        soft(0.1, 0.08, 0.03, 0.025),
        p("cream"),
        [-0.22 + s * 0.07, 1.335, 0.27],
        [0, 0, s * 0.35],
      ),
    ),
  ];
};

/** Gown: a long faceted skirt with an overskirt tier, hems and a sash tied at the back. */
const gown: Build = (_variant, p) => {
  const h = 0.98;
  const bottom = WAIST - h;
  const tier = 0.5;
  return [
    ...bodice("gown", p),
    mesh(
      "gown-skirt",
      flare(0.42, 0.78, h, 12),
      p("main"),
      [0, WAIST - h / 2, 0],
      [0, 0, 0],
      SKIRT_DEPTH,
    ),
    mesh(
      "gown-hem",
      flare(0.78, 0.8, 0.06, 12),
      p("shade"),
      [0, bottom + 0.03, 0],
      [0, 0, 0],
      [1, 1, 0.76],
    ),
    mesh(
      "gown-tier",
      flare(0.43, 0.66, tier, 12),
      p("main"),
      [0, WAIST - tier / 2, 0],
      [0, 0, 0],
      SKIRT_DEPTH,
    ),
    mesh(
      "gown-tier-hem",
      flare(0.66, 0.68, 0.04, 12),
      p("shade"),
      [0, WAIST - tier + 0.02, 0],
      [0, 0, 0],
      [1, 1, 0.76],
    ),
    mesh("gown-sash", soft(0.88, 0.08, 0.52, 0.03), p("cream"), [0, 1.33, 0]),
    mesh("gown-brooch", gem(0.035, 0), p("white"), [0, 1.33, 0.27]),
    mesh("gown-bow-knot", soft(0.07, 0.07, 0.04, 0.02), p("cream"), [0, 1.33, -0.275]),
    ...SIDES.flatMap(([side, s]) => [
      mesh(
        `gown-bow-loop-${side}`,
        soft(0.12, 0.09, 0.03, 0.025),
        p("cream"),
        [s * 0.085, 1.335, -0.27],
        [0, 0, -s * 0.35],
      ),
      mesh(
        `gown-bow-tail-${side}`,
        soft(0.05, 0.3, 0.02, 0.01),
        p("cream"),
        [s * 0.05, 1.16, -0.3],
        [0.12, 0, s * 0.15],
      ),
    ]),
  ];
};

const FOOT_Z = 0.06;

/** Sneakers: a soft upper on a white sole, with a toe cap, laces and a heel tab. */
const sneaker: Build = (_variant, p) => {
  const laces = merged([0.1, 0.16, 0.22].map((z) => block(0.14, 0.02, 0.03, [0, 0, z])));
  return SIDES.flatMap(([side, s]) => [
    mesh(`sneaker-upper-${side}`, soft(0.34, 0.18, 0.48, 0.06, 2), p("main"), [
      s * LEG_X,
      0.09,
      FOOT_Z,
    ]),
    mesh(`sneaker-sole-${side}`, soft(0.36, 0.05, 0.5, 0.02), p("white"), [
      s * LEG_X,
      0.025,
      FOOT_Z,
    ]),
    mesh(`sneaker-toe-${side}`, soft(0.3, 0.08, 0.12, 0.03), p("shade"), [s * LEG_X, 0.075, 0.255]),
    mesh(`sneaker-laces-${side}`, laces, p("shade"), [s * LEG_X, 0.185, 0]),
    mesh(`sneaker-heel-${side}`, soft(0.12, 0.08, 0.04, 0.015), p("shade"), [
      s * LEG_X,
      0.14,
      -0.18,
    ]),
  ]);
};

/** Boots: a tall upper on a dark sole, with a cuff, a toe cap and cream laces. */
const boot: Build = (_variant, p) => {
  const laces = merged([0.18, 0.24, 0.3].map((y) => block(0.14, 0.02, 0.02, [0, y, 0])));
  return SIDES.flatMap(([side, s]) => [
    mesh(`boot-upper-${side}`, soft(0.34, 0.38, 0.48, 0.06, 2), p("main"), [
      s * LEG_X,
      0.19,
      FOOT_Z,
    ]),
    mesh(`boot-sole-${side}`, soft(0.36, 0.06, 0.5, 0.02), p("ink"), [s * LEG_X, 0.03, FOOT_Z]),
    mesh(`boot-cuff-${side}`, soft(0.36, 0.06, 0.5, 0.025), p("shade"), [s * LEG_X, 0.36, FOOT_Z]),
    mesh(`boot-toe-${side}`, soft(0.3, 0.1, 0.14, 0.03), p("shade"), [s * LEG_X, 0.09, 0.245]),
    mesh(`boot-laces-${side}`, laces, p("cream"), [s * LEG_X, 0, 0.305]),
  ]);
};

/** Slippers: a plump rounded upper on a cream sole, with a band and a fluffy pompom. */
const slipper: Build = (_variant, p) =>
  SIDES.flatMap(([side, s]) => [
    mesh(`slipper-upper-${side}`, soft(0.34, 0.18, 0.48, 0.08, 2), p("main"), [
      s * LEG_X,
      0.09,
      FOOT_Z,
    ]),
    mesh(`slipper-sole-${side}`, soft(0.35, 0.03, 0.49, 0.012), p("cream"), [
      s * LEG_X,
      0.015,
      FOOT_Z,
    ]),
    mesh(`slipper-band-${side}`, soft(0.35, 0.05, 0.2, 0.02), p("shade"), [s * LEG_X, 0.155, 0.17]),
    mesh(`slipper-pompom-${side}`, gem(0.07, 1), p("white"), [s * LEG_X, 0.2, 0.26]),
  ]);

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
  "face-head": faceHead,
  "eyes-dot": eyesDot,
  "eyes-round": roundEyes("eyes-round", 0.09, 0.045),
  "eyes-sleepy": eyesSleepy,
  "eyes-big": roundEyes("eyes-big", 0.13, 0.065),
  "brows-thin": browsThin,
  "brows-bold": browsBold,
  "brows-arched": browsArched,
  "nose-button": noseButton,
  "nose-block": noseBlock,
  "mouth-smile": mouthSmile,
  "mouth-grin": mouthGrin,
  "mouth-flat": mouthFlat,
  "mouth-open": mouthOpen,
  "beard-stubble": beardStubble,
  "beard-full": beardFull,
  "beard-goatee": beardGoatee,
  "body-legs": bodyLegs,
  "skin-base": skinBase,
  "clothing-tee": tee,
  "clothing-hoodie": hoodie,
  "clothing-overalls": overalls,
  "dresses-aline": aline,
  "dresses-gown": gown,
  "shoes-sneaker": sneaker,
  "shoes-boot": boot,
  "shoes-slipper": slipper,
};

// --- Building and export ---------------------------------------------------------------

/** Build one model: a root named `<category>-<style>` with one child group per variant. */
export function buildModel(part: ModelPart): THREE.Group {
  const name = modelName(part.category, part.style);
  const build = BUILDERS[name];
  if (!build) throw new Error(`no model builder for ${name}`);
  const paint = palette(AUTHORED_COLOUR[name]);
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
