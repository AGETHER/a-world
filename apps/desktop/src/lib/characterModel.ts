// Character Workshop (CHW-1): builds the stylised, slightly blocky character from primitive
// three.js geometry. Original design, a prototype until authored assets exist (see
// docs/CHARACTER_WORKSHOP_ROADMAP.md). Pure scene-graph construction: no DOM, no I/O.

import * as THREE from "three";

import { CATEGORIES, NONE, optionFor, type CategoryId, type Look } from "./workshop";

const SKIN = "#f5c9a0";
const SKIN_SHADE = "#e9b184";
const INK = "#2f2a28";
const TROUSERS = "#5b6b8c";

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

// Layout (units ≈ "blocks"): feet at y=0, head centre at y≈2.55.
const HEAD_Y = 2.55;
const HEAD = 1.0;
const TORSO_Y = 1.45;

function base(): THREE.Group {
  const g = new THREE.Group();
  g.name = "base";
  // Head, ears, face.
  g.add(box(HEAD, HEAD, HEAD * 0.9, SKIN, 0, HEAD_Y, 0));
  g.add(box(0.12, 0.22, 0.18, SKIN_SHADE, -0.56, HEAD_Y, 0));
  g.add(box(0.12, 0.22, 0.18, SKIN_SHADE, 0.56, HEAD_Y, 0));
  const eyeZ = HEAD * 0.45 + 0.005;
  g.add(box(0.14, 0.2, 0.02, INK, -0.2, HEAD_Y + 0.05, eyeZ));
  g.add(box(0.14, 0.2, 0.02, INK, 0.2, HEAD_Y + 0.05, eyeZ));
  g.add(box(0.05, 0.06, 0.02, "#ffffff", -0.17, HEAD_Y + 0.1, eyeZ + 0.005));
  g.add(box(0.05, 0.06, 0.02, "#ffffff", 0.23, HEAD_Y + 0.1, eyeZ + 0.005));
  g.add(box(0.14, 0.08, 0.02, "#f29a9a", -0.32, HEAD_Y - 0.15, eyeZ));
  g.add(box(0.14, 0.08, 0.02, "#f29a9a", 0.32, HEAD_Y - 0.15, eyeZ));
  g.add(box(0.26, 0.05, 0.02, "#b5523b", 0, HEAD_Y - 0.25, eyeZ));
  // Neck, hands, legs (legs are trousers; clothing and dresses sit on top).
  g.add(box(0.3, 0.14, 0.3, SKIN_SHADE, 0, 2.0, 0));
  g.add(box(0.22, 0.22, 0.22, SKIN, -0.62, 0.92, 0));
  g.add(box(0.22, 0.22, 0.22, SKIN, 0.62, 0.92, 0));
  return g;
}

function legs(color: string): THREE.Group {
  const g = new THREE.Group();
  g.name = "legs";
  g.add(box(0.3, 0.8, 0.34, color, -0.18, 0.55, 0));
  g.add(box(0.3, 0.8, 0.34, color, 0.18, 0.55, 0));
  return g;
}

function clothing(style: string, color: string): THREE.Group {
  const g = new THREE.Group();
  const torso = box(0.86, 0.95, 0.5, color, 0, TORSO_Y, 0);
  g.add(torso);
  const sleeveLen = style === "tee" ? 0.35 : 0.62;
  const sleeveY = 1.85 - sleeveLen / 2;
  g.add(box(0.24, sleeveLen, 0.3, color, -0.56, sleeveY, 0));
  g.add(box(0.24, sleeveLen, 0.3, color, 0.56, sleeveY, 0));
  if (style === "tee") {
    // Short sleeves: show the forearms.
    g.add(box(0.2, 0.3, 0.24, SKIN, -0.6, 1.2, 0));
    g.add(box(0.2, 0.3, 0.24, SKIN, 0.6, 1.2, 0));
  }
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

function dress(style: string, color: string): THREE.Group {
  const g = new THREE.Group();
  g.add(box(0.86, 0.6, 0.5, color, 0, 1.62, 0));
  g.add(box(0.24, 0.3, 0.3, color, -0.56, 1.7, 0));
  g.add(box(0.24, 0.3, 0.3, color, 0.56, 1.7, 0));
  g.add(box(0.2, 0.4, 0.24, SKIN, -0.6, 1.28, 0));
  g.add(box(0.2, 0.4, 0.24, SKIN, 0.6, 1.28, 0));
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

function hair(style: string, color: string, hatOn: boolean): THREE.Group {
  const g = new THREE.Group();
  const top = HEAD_Y + HEAD / 2;
  if (style === "crop") {
    g.add(box(1.06, 0.22, 0.98, color, 0, top + 0.05, 0));
    g.add(box(1.06, 0.6, 0.2, color, 0, HEAD_Y + 0.15, -0.4));
    g.add(box(0.5, 0.14, 0.1, color, -0.2, top - 0.1, 0.43));
  }
  if (style === "puff" && !hatOn) {
    g.add(sphere(0.62, color, 0, top + 0.2, -0.05, 0.75));
  } else if (style === "puff") {
    g.add(box(1.06, 0.5, 0.3, color, 0, HEAD_Y + 0.1, -0.38));
  }
  if (style === "bob") {
    g.add(box(1.1, 0.24, 1.0, color, 0, top + 0.06, 0));
    g.add(box(0.16, 0.85, 0.9, color, -0.57, HEAD_Y - 0.08, -0.02));
    g.add(box(0.16, 0.85, 0.9, color, 0.57, HEAD_Y - 0.08, -0.02));
    g.add(box(1.1, 0.85, 0.16, color, 0, HEAD_Y - 0.08, -0.45));
    g.add(box(1.0, 0.16, 0.1, color, 0, top - 0.08, 0.44));
  }
  if (style === "spikes") {
    g.add(box(1.04, 0.14, 0.96, color, 0, top + 0.02, 0));
    if (!hatOn) {
      for (const [x, z] of [
        [-0.3, 0.2],
        [0, 0.25],
        [0.3, 0.2],
        [-0.2, -0.2],
        [0.2, -0.2],
      ] as const) {
        const spike = new THREE.Mesh(new THREE.ConeGeometry(0.16, 0.42, 4), mat(color));
        spike.position.set(x, top + 0.28, z);
        spike.castShadow = true;
        g.add(spike);
      }
    }
  }
  return g;
}

function beard(style: string, color: string): THREE.Group {
  const g = new THREE.Group();
  const z = HEAD * 0.45 + 0.02;
  if (style === "stubble") {
    const m = box(0.9, 0.3, 0.02, color, 0, HEAD_Y - 0.33, z);
    (m.material as THREE.MeshStandardMaterial).transparent = true;
    (m.material as THREE.MeshStandardMaterial).opacity = 0.35;
    g.add(m);
  }
  if (style === "full") {
    g.add(box(1.02, 0.42, 0.14, color, 0, HEAD_Y - 0.36, z));
    g.add(box(0.6, 0.22, 0.14, color, 0, HEAD_Y - 0.62, z - 0.02));
    g.add(box(0.12, 0.55, 0.9, color, -0.5, HEAD_Y - 0.2, 0));
    g.add(box(0.12, 0.55, 0.9, color, 0.5, HEAD_Y - 0.2, 0));
    // Keep the smile visible.
    g.add(box(0.26, 0.05, 0.02, "#b5523b", 0, HEAD_Y - 0.25, z + 0.075));
  }
  if (style === "goatee") {
    g.add(box(0.3, 0.26, 0.12, color, 0, HEAD_Y - 0.44, z));
    g.add(box(0.4, 0.06, 0.06, color, 0, HEAD_Y - 0.18, z));
  }
  return g;
}

function accessory(style: string, color: string): THREE.Group {
  const g = new THREE.Group();
  const top = HEAD_Y + HEAD / 2;
  const z = HEAD * 0.45 + 0.04;
  if (style === "glasses") {
    for (const x of [-0.2, 0.2]) {
      const ring = new THREE.Mesh(new THREE.TorusGeometry(0.15, 0.03, 8, 24), mat(color));
      ring.position.set(x, HEAD_Y + 0.05, z);
      g.add(ring);
    }
    g.add(box(0.12, 0.03, 0.03, color, 0, HEAD_Y + 0.07, z));
  }
  if (style === "cap") {
    g.add(box(1.08, 0.3, 1.0, color, 0, top + 0.12, 0));
    g.add(box(0.9, 0.06, 0.45, color, 0, top + 0.0, 0.62));
    g.add(sphere(0.06, "#ffffff", 0, top + 0.3, 0));
  }
  if (style === "beanie") {
    g.add(box(1.08, 0.36, 1.0, color, 0, top + 0.14, 0));
    g.add(box(1.12, 0.14, 1.04, "#fdfbf6", 0, top - 0.04, 0));
    g.add(sphere(0.14, "#fdfbf6", 0, top + 0.42, 0));
  }
  if (style === "headphones") {
    const band = new THREE.Mesh(new THREE.TorusGeometry(0.6, 0.05, 8, 24, Math.PI), mat(color));
    band.position.set(0, HEAD_Y + 0.05, 0);
    g.add(band);
    g.add(box(0.16, 0.34, 0.34, color, -0.62, HEAD_Y, 0));
    g.add(box(0.16, 0.34, 0.34, color, 0.62, HEAD_Y, 0));
  }
  if (style === "scarf") {
    g.add(box(0.96, 0.2, 0.6, color, 0, 1.98, 0));
    g.add(box(0.2, 0.55, 0.08, color, 0.2, 1.65, 0.3));
  }
  return g;
}

/** Group names in the built model, one per category; the tests rely on them. */
export const PART_NAME: Record<CategoryId, string> = {
  hair: "part:hair",
  beard: "part:beard",
  clothing: "part:clothing",
  dresses: "part:dresses",
  shoes: "part:shoes",
  accessories: "part:accessories",
};

/** Build the full character for a look. Disposing the old model is the caller's job. */
export function buildCharacter(look: Look): THREE.Group {
  const root = new THREE.Group();
  root.name = "character";
  root.add(base());

  const pick = (c: CategoryId) => optionFor(c, look[c]);
  const hat = pick("accessories");
  const hatOn = hat.style === "cap" || hat.style === "beanie";
  const wearingDress = pick("dresses").id !== NONE;

  const parts: Record<CategoryId, THREE.Group> = {
    hair: hair(pick("hair").style, pick("hair").color, hatOn),
    beard: beard(pick("beard").style, pick("beard").color),
    clothing: wearingDress
      ? new THREE.Group()
      : clothing(pick("clothing").style, pick("clothing").color),
    dresses: wearingDress ? dress(pick("dresses").style, pick("dresses").color) : new THREE.Group(),
    shoes: shoes(pick("shoes").style, pick("shoes").color),
    accessories: accessory(hat.style, hat.color),
  };
  if (wearingDress) root.add(legs(SKIN));
  else if (pick("clothing").style !== "overalls") root.add(legs(TROUSERS));
  for (const { id } of CATEGORIES) {
    parts[id].name = PART_NAME[id];
    parts[id].userData = { option: look[id] };
    root.add(parts[id]);
  }
  return root;
}

/** Free GPU resources of a model built by `buildCharacter`. */
export function disposeCharacter(model: THREE.Object3D): void {
  model.traverse((o) => {
    if (o instanceof THREE.Mesh) {
      o.geometry.dispose();
      (o.material as THREE.Material).dispose();
    }
  });
}
