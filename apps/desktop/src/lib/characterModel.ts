// Character Workshop (CHW-1, CHW-2, CHW-5): builds the stylised, slightly blocky character.
// Every part uses its authored model (`lib/partAssets.ts`, CHW-5) when it is loaded; before
// the models load, or when one is missing, the part is built from primitive three.js
// geometry. Original design.
// Pure scene-graph construction: no DOM, no I/O.

import * as THREE from "three";

import { ARM_GROUP, ARM_PIVOT, BODY_FRAME } from "./assetSpec";
import {
  NO_ASSETS,
  SHARED_GEOMETRY,
  SHARED_STYLE,
  VARIANT,
  placePart,
  type PartAssets,
} from "./partAssets";
import {
  CATEGORIES,
  NONE,
  colourOf,
  isColourCategory,
  optionFor,
  type CategoryId,
  type Look,
} from "./workshop";

const INK = "#2f2a28";
/** How far a full beard stands out of the face; the mouth moves in front of it. */
const FULL_BEARD_DEPTH = 0.09;
const TROUSERS = "#5b6b8c";

/** Proportions of a body type: the width and the height of the body, and the head size. */
export interface BodyShape {
  width: number;
  height: number;
  head: number;
}

export const BODY_SHAPES = {
  slim: { width: 0.85, height: 1.03, head: 0.94 },
  regular: { width: 1, height: 1, head: 1 },
  sturdy: { width: 1.2, height: 0.94, head: 1.04 },
  tall: { width: 0.94, height: 1.14, head: 0.95 },
  short: { width: 1.06, height: 0.8, head: 1.1 },
} satisfies Record<string, BodyShape>;

/** Head proportions per face shape. */
export interface FaceShape {
  w: number;
  h: number;
  d: number;
}

export const FACE_SHAPES = {
  square: { w: 1, h: 1, d: 0.9 },
  round: { w: 1.08, h: 0.94, d: 0.96 },
  long: { w: 0.92, h: 1.12, d: 0.88 },
} satisfies Record<string, FaceShape>;

/** The body type of a style; an unknown style falls back to the regular body. */
export function bodyShapeOf(style: string): BodyShape {
  return (BODY_SHAPES as Record<string, BodyShape>)[style] ?? BODY_SHAPES.regular;
}

/** The face shape of a style; an unknown style falls back to the square face. */
export function faceShapeOf(style: string): FaceShape {
  return (FACE_SHAPES as Record<string, FaceShape>)[style] ?? FACE_SHAPES.square;
}

// Canonical layout (the "regular" proportions): feet at y=0, neck top at y=2.07.
const NECK_TOP = 2.07;
// The head sinks a little into the neck, so the two never show a gap.
const HEAD_OVERLAP = 0.02;

/** The head in its own frame: the origin is the centre of the head. */
interface Head {
  w: number;
  h: number;
  d: number;
  /** Local y of the top of the head. */
  top: number;
  /** Local z of the face plane. */
  front: number;
  skin: string;
  shade: string;
}

function mat(color: string): THREE.MeshStandardMaterial {
  return new THREE.MeshStandardMaterial({ color, roughness: 0.65, metalness: 0 });
}

/** A box with slightly softened look: plain BoxGeometry keeps the blocky charm. */
function box(w: number, h: number, d: number, color: string, x = 0, y = 0, z = 0): THREE.Mesh {
  const mesh = new THREE.Mesh(new THREE.BoxGeometry(w, h, d), mat(color));
  mesh.position.set(x, y, z);
  mesh.castShadow = true;
  mesh.receiveShadow = true;
  return mesh;
}

function sphere(r: number, color: string, x = 0, y = 0, z = 0, sy = 1): THREE.Mesh {
  const mesh = new THREE.Mesh(new THREE.SphereGeometry(r, 24, 16), mat(color));
  mesh.position.set(x, y, z);
  mesh.scale.y = sy;
  mesh.castShadow = true;
  return mesh;
}

function cylinder(rt: number, rb: number, h: number, color: string, y = 0): THREE.Mesh {
  const mesh = new THREE.Mesh(new THREE.CylinderGeometry(rt, rb, h, 24), mat(color));
  mesh.position.y = y;
  mesh.castShadow = true;
  return mesh;
}

/**
 * The arm group of one side (CHW-6). Its origin is the shoulder pivot, so the pieces inside
 * are placed relative to the pivot and the whole arm turns at the shoulder. The sides are the
 * character's own: it faces +z, so its left arm is at +x and its right arm at -x.
 */
function armGroup(side: "left" | "right", pieces: THREE.Mesh[]): THREE.Group {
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

/** A darker variant of a colour, used for the shaded side of the skin. */
function darken(hex: string, amount: number): string {
  const value = hex.replace("#", "");
  const channels = [0, 2, 4].map((i) =>
    Math.round(parseInt(value.slice(i, i + 2), 16) * (1 - amount))
      .toString(16)
      .padStart(2, "0"),
  );
  return `#${channels.join("")}`;
}

// --- Head and face -----------------------------------------------------------------

function face(faceShape: FaceShape, head: Head): THREE.Group {
  const g = new THREE.Group();
  g.add(box(faceShape.w, faceShape.h, faceShape.d, head.skin, 0, 0, 0));
  g.add(box(0.12, 0.22, 0.18, head.shade, -faceShape.w / 2 - 0.06, 0, 0));
  g.add(box(0.12, 0.22, 0.18, head.shade, faceShape.w / 2 + 0.06, 0, 0));
  // Cheeks.
  g.add(box(0.14, 0.08, 0.02, "#f29a9a", -0.32 * faceShape.w, -0.15, head.front + 0.005));
  g.add(box(0.14, 0.08, 0.02, "#f29a9a", 0.32 * faceShape.w, -0.15, head.front + 0.005));
  return g;
}

function eyes(style: string, head: Head): THREE.Group {
  const g = new THREE.Group();
  const x = 0.2 * head.w;
  const y = 0.05;
  const z = head.front + 0.005;
  if (style === "dot") {
    for (const s of [-1, 1]) g.add(box(0.1, 0.1, 0.02, INK, s * x, y, z));
  }
  if (style === "round") {
    for (const s of [-1, 1]) {
      const eye = sphere(0.09, INK, s * x, y, z);
      eye.scale.z = 0.3;
      g.add(eye);
      g.add(box(0.045, 0.05, 0.02, "#ffffff", s * x - 0.03, y + 0.04, z + 0.035));
    }
  }
  if (style === "sleepy") {
    for (const s of [-1, 1]) {
      g.add(box(0.17, 0.045, 0.02, INK, s * x, y - 0.03, z));
      g.add(box(0.05, 0.05, 0.02, INK, s * x + 0.06, y - 0.03, z));
    }
  }
  if (style === "big") {
    for (const s of [-1, 1]) {
      const eye = sphere(0.13, INK, s * x, y, z);
      eye.scale.z = 0.3;
      g.add(eye);
      g.add(box(0.07, 0.07, 0.02, "#ffffff", s * x - 0.05, y + 0.06, z + 0.05));
    }
  }
  return g;
}

function brows(style: string, head: Head): THREE.Group {
  const g = new THREE.Group();
  const x = 0.2 * head.w;
  const y = 0.24;
  const z = head.front + 0.01;
  if (style === "thin") {
    for (const s of [-1, 1]) g.add(box(0.18, 0.028, 0.02, INK, s * x, y, z));
  }
  if (style === "bold") {
    for (const s of [-1, 1]) g.add(box(0.2, 0.07, 0.02, INK, s * x, y, z));
  }
  if (style === "arched") {
    for (const s of [-1, 1]) {
      const arch = new THREE.Mesh(new THREE.TorusGeometry(0.11, 0.022, 6, 14, Math.PI), mat(INK));
      arch.position.set(s * x, y - 0.06, z);
      g.add(arch);
    }
  }
  return g;
}

function nose(style: string, head: Head): THREE.Group {
  const g = new THREE.Group();
  const z = head.front + 0.01;
  if (style === "button") g.add(sphere(0.055, head.shade, 0, -0.12, z));
  if (style === "block") g.add(box(0.09, 0.08, 0.06, head.shade, 0, -0.12, z));
  return g;
}

function mouth(style: string, head: Head, beardStyle: string): THREE.Group {
  const g = new THREE.Group();
  // A full beard covers the lower face, so the mouth moves in front of it.
  const z = head.front + 0.012 + (beardStyle === "full" ? FULL_BEARD_DEPTH : 0);
  if (style === "smile") g.add(box(0.26, 0.05, 0.02, "#b5523b", 0, -0.25, z));
  if (style === "flat") g.add(box(0.22, 0.035, 0.02, "#b5523b", 0, -0.25, z));
  if (style === "grin") {
    g.add(box(0.34, 0.08, 0.02, "#b5523b", 0, -0.25, z));
    g.add(box(0.3, 0.03, 0.02, "#fdfbf6", 0, -0.22, z + 0.005));
  }
  if (style === "open") {
    g.add(box(0.18, 0.14, 0.02, "#8c3a2a", 0, -0.25, z));
    g.add(box(0.1, 0.05, 0.02, "#e88b8b", 0, -0.29, z + 0.005));
  }
  return g;
}

// --- Hair, beard and accessories ----------------------------------------------------

function hair(style: string, color: string, hatOn: boolean, head: Head): THREE.Group {
  const g = new THREE.Group();
  const { top, w, d, front } = head;
  if (style === "crop") {
    g.add(box(1.06 * w, 0.22, 0.98 * d, color, 0, top + 0.05, 0));
    g.add(box(1.06 * w, 0.6, 0.2, color, 0, 0.15, -0.4 * d));
    g.add(box(0.5 * w, 0.14, 0.1, color, -0.2 * w, top - 0.1, front - 0.02));
  }
  if (style === "puff" && !hatOn) {
    g.add(sphere(0.6 * w, color, 0, top + 0.2, -0.05, 0.75));
  } else if (style === "puff") {
    g.add(box(1.06 * w, 0.5, 0.3, color, 0, 0.1, -0.38 * d));
  }
  if (style === "bob") {
    g.add(box(1.1 * w, 0.24, 1.0 * d, color, 0, top + 0.06, 0));
    g.add(box(0.16, 0.85, 0.9 * d, color, -0.57 * w, -0.08, -0.02));
    g.add(box(0.16, 0.85, 0.9 * d, color, 0.57 * w, -0.08, -0.02));
    g.add(box(1.1 * w, 0.85, 0.16, color, 0, -0.08, -0.45 * d));
    g.add(box(1.0 * w, 0.16, 0.1, color, 0, top - 0.08, front + 0.03));
  }
  if (style === "spikes") {
    g.add(box(1.04 * w, 0.14, 0.96 * d, color, 0, top + 0.02, 0));
    if (!hatOn) {
      for (const [x, z] of [
        [-0.3, 0.2],
        [0, 0.25],
        [0.3, 0.2],
        [-0.2, -0.2],
        [0.2, -0.2],
      ] as const) {
        const spike = new THREE.Mesh(new THREE.ConeGeometry(0.16, 0.42, 4), mat(color));
        spike.position.set(x * w, top + 0.28, z * d);
        spike.castShadow = true;
        g.add(spike);
      }
    }
  }
  return g;
}

function beard(style: string, color: string, head: Head): THREE.Group {
  const g = new THREE.Group();
  const { w, d, front } = head;
  const z = front + 0.025;
  if (style === "stubble") {
    const m = box(0.9 * w, 0.3, 0.02, color, 0, -0.33, z - 0.015);
    (m.material as THREE.MeshStandardMaterial).transparent = true;
    (m.material as THREE.MeshStandardMaterial).opacity = 0.35;
    g.add(m);
  }
  if (style === "full") {
    g.add(box(1.02 * w, 0.42, 0.14, color, 0, -0.36, z));
    g.add(box(0.6 * w, 0.22, 0.14, color, 0, -0.62, z - 0.02));
    g.add(box(0.12, 0.55, 0.9 * d, color, -0.5 * w, -0.2, 0));
    g.add(box(0.12, 0.55, 0.9 * d, color, 0.5 * w, -0.2, 0));
  }
  if (style === "goatee") {
    g.add(box(0.3 * w, 0.26, 0.12, color, 0, -0.44, z));
    g.add(box(0.4 * w, 0.06, 0.06, color, 0, -0.18, z));
  }
  return g;
}

function accessory(style: string, color: string, head: Head): THREE.Group {
  const g = new THREE.Group();
  const { top, w, d, front, h } = head;
  if (style === "glasses") {
    for (const s of [-1, 1]) {
      const ring = new THREE.Mesh(new THREE.TorusGeometry(0.15, 0.03, 8, 24), mat(color));
      ring.position.set(s * 0.2 * w, 0.05, front + 0.04);
      g.add(ring);
    }
    g.add(box(0.12, 0.03, 0.03, color, 0, 0.07, front + 0.04));
  }
  if (style === "cap") {
    g.add(box(1.08 * w, 0.3, 1.0 * d, color, 0, top + 0.12, 0));
    g.add(box(0.9 * w, 0.06, 0.45, color, 0, top + 0.0, front + 0.17));
    g.add(sphere(0.06, "#ffffff", 0, top + 0.3, 0));
  }
  if (style === "beanie") {
    g.add(box(1.08 * w, 0.36, 1.0 * d, color, 0, top + 0.14, 0));
    g.add(box(1.12 * w, 0.14, 1.04 * d, "#fdfbf6", 0, top - 0.04, 0));
    g.add(sphere(0.14, "#fdfbf6", 0, top + 0.42, 0));
  }
  if (style === "headphones") {
    const band = new THREE.Mesh(new THREE.TorusGeometry(0.6 * w, 0.05, 8, 24, Math.PI), mat(color));
    band.position.set(0, 0.05, 0);
    g.add(band);
    g.add(box(0.16, 0.34, 0.34, color, -0.62 * w, 0, 0));
    g.add(box(0.16, 0.34, 0.34, color, 0.62 * w, 0, 0));
  }
  if (style === "scarf") {
    const neck = -h / 2 - 0.07;
    g.add(box(0.96 * w, 0.2, 0.6, color, 0, neck, 0));
    g.add(box(0.2, 0.55, 0.08, color, 0.2, neck - 0.33, 0.3));
  }
  return g;
}

// --- Body and clothes ----------------------------------------------------------------

function legs(color: string): THREE.Group {
  const g = new THREE.Group();
  g.add(box(0.3, 0.8, 0.34, color, -0.18, 0.55, 0));
  g.add(box(0.3, 0.8, 0.34, color, 0.18, 0.55, 0));
  return g;
}

function clothing(style: string, color: string, skinColor: string): THREE.Group {
  const g = new THREE.Group();
  g.add(box(0.86, 0.95, 0.5, color, 0, 1.45, 0));
  // Long sleeves and bare forearms reach down onto the hand (top at y 1.03), so a raised
  // arm (CHW-6 poses) shows no gap.
  const sleeveLen = style === "tee" ? 0.35 : 0.85;
  const sleeveY = 1.85 - sleeveLen / 2;
  const left: THREE.Mesh[] = [box(0.24, sleeveLen, 0.3, color, 0.56, sleeveY, 0)];
  const right: THREE.Mesh[] = [box(0.24, sleeveLen, 0.3, color, -0.56, sleeveY, 0)];
  if (style === "tee") {
    // Short sleeves: show the forearms.
    left.push(box(0.2, 0.52, 0.24, skinColor, 0.6, 1.26, 0));
    right.push(box(0.2, 0.52, 0.24, skinColor, -0.6, 1.26, 0));
  }
  g.add(armGroup("left", left));
  g.add(armGroup("right", right));
  if (style === "hoodie") {
    g.add(box(0.7, 0.3, 0.3, color, 0, 1.92, -0.22));
    g.add(box(0.4, 0.2, 0.02, "#ffffff", 0, 1.25, 0.26));
  }
  if (style === "overalls") {
    g.add(box(0.88, 0.4, 0.52, "#fdfbf6", 0, 1.75, 0));
    g.add(box(0.12, 0.42, 0.02, color, -0.25, 1.75, 0.27));
    g.add(box(0.12, 0.42, 0.02, color, 0.25, 1.75, 0.27));
    g.add(box(0.3, 0.8, 0.36, color, -0.18, 0.55, 0));
    g.add(box(0.3, 0.8, 0.36, color, 0.18, 0.55, 0));
  }
  return g;
}

function dress(style: string, color: string, skinColor: string): THREE.Group {
  const g = new THREE.Group();
  g.add(box(0.86, 0.6, 0.5, color, 0, 1.62, 0));
  g.add(
    armGroup("left", [
      box(0.24, 0.3, 0.3, color, 0.56, 1.7, 0),
      box(0.2, 0.57, 0.24, skinColor, 0.6, 1.285, 0),
    ]),
  );
  g.add(
    armGroup("right", [
      box(0.24, 0.3, 0.3, color, -0.56, 1.7, 0),
      box(0.2, 0.57, 0.24, skinColor, -0.6, 1.285, 0),
    ]),
  );
  const skirtH = style === "gown" ? 0.98 : 0.75;
  const skirt = cylinder(0.42, style === "gown" ? 0.78 : 0.62, skirtH, color, 1.32 - skirtH / 2);
  skirt.scale.z = 0.75;
  g.add(skirt);
  g.add(box(0.88, 0.08, 0.52, "#fdfbf6", 0, 1.33, 0));
  return g;
}

function shoes(style: string, color: string): THREE.Group {
  const g = new THREE.Group();
  const h = style === "boot" ? 0.38 : 0.18;
  for (const x of [-0.18, 0.18]) {
    g.add(box(0.34, h, 0.48, color, x, h / 2, 0.06));
    if (style === "sneaker") g.add(box(0.36, 0.05, 0.5, "#ffffff", x, 0.025, 0.06));
    if (style === "slipper") g.add(sphere(0.07, "#ffffff", x, 0.2, 0.26));
    if (style === "boot") g.add(box(0.36, 0.06, 0.5, INK, x, 0.03, 0.06));
  }
  return g;
}

/** The skin surfaces outside the head: the neck and the hands. */
function skin(skinColor: string, shade: string): THREE.Group {
  const g = new THREE.Group();
  // The neck reaches into the head, so the breathing never opens a gap between the two.
  g.add(box(0.3, 0.2, 0.3, shade, 0, 2.0, 0));
  g.add(armGroup("left", [box(0.22, 0.22, 0.22, skinColor, 0.62, 0.92, 0)]));
  g.add(armGroup("right", [box(0.22, 0.22, 0.22, skinColor, -0.62, 0.92, 0)]));
  return g;
}

/** Group names in the built model, one per category; the tests rely on them. */
export const PART_NAME: Record<CategoryId, string> = {
  body: "part:body",
  face: "part:face",
  eyes: "part:eyes",
  brows: "part:brows",
  nose: "part:nose",
  mouth: "part:mouth",
  skin: "part:skin",
  hair: "part:hair",
  beard: "part:beard",
  clothing: "part:clothing",
  dresses: "part:dresses",
  shoes: "part:shoes",
  accessories: "part:accessories",
};

// The parts that follow the body proportions, and the parts that follow the head.
const BODY_PARTS: CategoryId[] = ["body", "clothing", "dresses", "skin"];
const HEAD_PARTS: CategoryId[] = [
  "face",
  "eyes",
  "brows",
  "nose",
  "mouth",
  "hair",
  "beard",
  "accessories",
];

/** Wraps an authored part so the category group stays a plain group of its own. */
function authored(part: THREE.Group | null): THREE.Group | null {
  if (!part) return null;
  const g = new THREE.Group();
  g.add(part);
  return g;
}

/**
 * Build the full character for a look. Parts found in `assets` use the authored model, the
 * rest the primitive shapes. Disposing the old model is the caller's job.
 */
export function buildCharacter(look: Look, assets: PartAssets = NO_ASSETS): THREE.Group {
  const root = new THREE.Group();
  root.name = "character";

  const bodyShape = bodyShapeOf(optionFor("body", look.body).style);
  const faceShape = faceShapeOf(optionFor("face", look.face).style);
  const skinOption = optionFor("skin", look.skin);
  const skinColor = skinOption.color;
  const shade = darken(skinColor, 0.18);

  // The head sits on the neck of the scaled body, so its height follows the body type.
  const headHeight = faceShape.h * bodyShape.head;
  const headY = NECK_TOP * bodyShape.height - HEAD_OVERLAP * bodyShape.head + headHeight / 2;
  const head: Head = {
    w: faceShape.w,
    h: faceShape.h,
    d: faceShape.d,
    top: faceShape.h / 2,
    // The face plane: the front surface of the head.
    front: faceShape.d / 2,
    skin: skinColor,
    shade,
  };

  const pick = (category: CategoryId) => optionFor(category, look[category]);
  const hat = pick("accessories");
  const hatOn = hat.style === "cap" || hat.style === "beanie";
  const beardStyle = pick("beard").style;
  const wearingDress = pick("dresses").id !== NONE;

  // The body scales from the feet, so every type keeps standing on the podium.
  const bodyGroup = new THREE.Group();
  bodyGroup.name = "body-scale";
  bodyGroup.scale.set(bodyShape.width, bodyShape.height, bodyShape.width);
  // The rig (CHW-6) breathes and bobs this group: it remembers the values as they were built.
  bodyGroup.userData = { baseY: bodyGroup.position.y, baseScaleY: bodyGroup.scale.y };
  root.add(bodyGroup);

  const headGroup = new THREE.Group();
  headGroup.name = "head-scale";
  headGroup.position.set(0, headY, 0);
  headGroup.scale.setScalar(bodyShape.head);
  headGroup.userData = { baseRotation: { x: 0, y: 0, z: 0 } };
  root.add(headGroup);

  // Authored models (CHW-5) where they exist, the primitive shapes otherwise.
  const skinPaint = { skin: skinColor, skinShade: shade };
  const fromAsset = (
    category: CategoryId,
    style: string,
    main?: string,
    variant: string = VARIANT.free,
  ) =>
    authored(
      placePart(
        assets,
        category,
        style,
        variant,
        main === undefined ? skinPaint : { ...skinPaint, main },
        BODY_FRAME.includes(category) ? null : head,
      ),
    );
  const legColour = wearingDress ? skinColor : TROUSERS;

  // A full beard covers the lower face, so the mouth moves in front of it.
  const authoredMouth = fromAsset("mouth", pick("mouth").style);
  if (authoredMouth && beardStyle === "full") authoredMouth.position.z += FULL_BEARD_DEPTH;

  const parts: Record<CategoryId, THREE.Group> = {
    body: fromAsset("body", SHARED_STYLE.body, legColour) ?? legs(legColour),
    face: fromAsset("face", SHARED_STYLE.face) ?? face(faceShape, head),
    eyes: fromAsset("eyes", pick("eyes").style) ?? eyes(pick("eyes").style, head),
    brows: fromAsset("brows", pick("brows").style) ?? brows(pick("brows").style, head),
    nose: fromAsset("nose", pick("nose").style) ?? nose(pick("nose").style, head),
    mouth: authoredMouth ?? mouth(pick("mouth").style, head, beardStyle),
    skin: fromAsset("skin", SHARED_STYLE.skin) ?? skin(skinColor, shade),
    hair:
      fromAsset(
        "hair",
        pick("hair").style,
        colourOf(look, "hair"),
        hatOn ? VARIANT.underHat : VARIANT.free,
      ) ?? hair(pick("hair").style, colourOf(look, "hair"), hatOn, head),
    beard:
      fromAsset("beard", beardStyle, colourOf(look, "beard")) ??
      beard(beardStyle, colourOf(look, "beard"), head),
    clothing: wearingDress
      ? new THREE.Group()
      : (fromAsset("clothing", pick("clothing").style, colourOf(look, "clothing")) ??
        clothing(pick("clothing").style, colourOf(look, "clothing"), skinColor)),
    dresses: wearingDress
      ? (fromAsset("dresses", pick("dresses").style, colourOf(look, "dresses")) ??
        dress(pick("dresses").style, colourOf(look, "dresses"), skinColor))
      : new THREE.Group(),
    shoes:
      fromAsset("shoes", pick("shoes").style, colourOf(look, "shoes")) ??
      shoes(pick("shoes").style, colourOf(look, "shoes")),
    accessories:
      fromAsset("accessories", hat.style, colourOf(look, "accessories")) ??
      accessory(hat.style, colourOf(look, "accessories"), head),
  };

  for (const { id } of CATEGORIES) {
    const part = parts[id];
    part.name = PART_NAME[id];
    part.userData = isColourCategory(id)
      ? { option: look[id], colour: colourOf(look, id) }
      : { option: look[id] };
    if (BODY_PARTS.includes(id)) bodyGroup.add(part);
    else if (HEAD_PARTS.includes(id)) headGroup.add(part);
    else root.add(part);
  }
  // The shoes stand on the floor, so only their width follows the body type.
  parts.shoes.scale.set(bodyShape.width, 1, bodyShape.width);
  // The rig blinks by scaling the eyes, so it needs the scale as it was built.
  parts.eyes.userData.baseScaleY = parts.eyes.scale.y;

  return root;
}

/** Free GPU resources of a model built by `buildCharacter`. */
export function disposeCharacter(model: THREE.Object3D): void {
  model.traverse((o) => {
    if (o instanceof THREE.Mesh) {
      // Authored parts share their geometry with the asset cache; their materials are copies.
      if (!o.userData[SHARED_GEOMETRY]) o.geometry.dispose();
      (o.material as THREE.Material).dispose();
    }
  });
}
