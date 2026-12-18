// Character Workshop (CHW-6): the rig that puts a pose frame on a built character.
//
// The frames come from `lib/poses.ts` (pure numbers). This module only writes them onto the
// scene graph: the arm groups turn at the shoulder, the head tilts, the body breathes and the
// eyes blink. The values a group was built with are remembered in `userData`, so a frame can
// be applied again and again without the numbers piling up.

import * as THREE from "three";

import { ARM_GROUP } from "./assetSpec";
import { PART_NAME } from "./characterModel";
import type { PoseFrame } from "./poses";

/** The group that holds the body parts; it scales with the body type and breathes. */
export const BODY_GROUP = "body-scale";
/** The group that holds the head parts. */
export const HEAD_GROUP = "head-scale";

interface BaseData {
  baseY?: number;
  baseScaleY?: number;
  baseRotation?: { x: number; y: number; z: number };
}

/** The y of a group as it was built; remembered, so a frame never adds up. */
function baseY(object: THREE.Object3D): number {
  const data = object.userData as BaseData;
  if (data.baseY === undefined) data.baseY = object.position.y;
  return data.baseY;
}

/** The y scale of a group as it was built; remembered, so a frame never adds up. */
function baseScaleY(object: THREE.Object3D): number {
  const data = object.userData as BaseData;
  if (data.baseScaleY === undefined) data.baseScaleY = object.scale.y;
  return data.baseScaleY;
}

/** The rotation of a group as it was built; the pose is composed with it. */
function baseRotation(object: THREE.Object3D): { x: number; y: number; z: number } {
  const data = object.userData as BaseData;
  if (!data.baseRotation)
    data.baseRotation = {
      x: object.rotation.x,
      y: object.rotation.y,
      z: object.rotation.z,
    };
  return data.baseRotation;
}

/**
 * Puts a frame on the character: every arm group turns at the shoulder, the head turns, the
 * body breathes and bobs and the eyes blink. The groups that are not there are skipped, so the
 * same frame works for the primitive shapes and for the authored models.
 */
export function applyPose(model: THREE.Object3D, frame: PoseFrame): void {
  model.traverse((object) => {
    if (object.name === ARM_GROUP.left) {
      object.rotation.set(frame.armLeft.x, frame.armLeft.y, frame.armLeft.z);
    } else if (object.name === ARM_GROUP.right) {
      object.rotation.set(frame.armRight.x, frame.armRight.y, frame.armRight.z);
    } else if (object.name === PART_NAME.eyes) {
      // The eyes close by squashing, so the face keeps its shape.
      object.scale.y = baseScaleY(object) * (1 - 0.9 * frame.blink);
    }
  });

  const body = model.getObjectByName(BODY_GROUP);
  if (body) {
    body.position.y = baseY(body) + frame.bodyBob;
    body.scale.y = baseScaleY(body) * frame.breath;
  }

  const head = model.getObjectByName(HEAD_GROUP);
  if (head) {
    const base = baseRotation(head);
    head.rotation.set(base.x + frame.head.x, base.y + frame.head.y, base.z + frame.head.z);
  }
}
