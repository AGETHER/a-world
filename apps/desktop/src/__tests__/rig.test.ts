import * as THREE from "three";
import { beforeAll, describe, expect, it } from "vitest";

import { ARM_GROUP, ARM_PIVOT } from "../lib/assetSpec";
import { PART_NAME, buildCharacter } from "../lib/characterModel";
import { NO_ASSETS, loadPartAssets, type PartAssets } from "../lib/partAssets";
import { poseFrame } from "../lib/poses";
import { applyPose } from "../lib/rig";
import { DEFAULT_LOOK, type Look } from "../lib/workshop";

let assets: PartAssets = NO_ASSETS;
beforeAll(async () => {
  assets = await loadPartAssets();
});

function named(model: THREE.Object3D, name: string): THREE.Object3D[] {
  const found: THREE.Object3D[] = [];
  model.traverse((object) => {
    if (object.name === name) found.push(object);
  });
  return found;
}

const look = (patch: Partial<Look>): Look => ({ ...DEFAULT_LOOK, ...patch });

/** Where the hand of the right arm ends up in the world. */
function rightHand(model: THREE.Object3D): THREE.Vector3 {
  const arm = named(model, ARM_GROUP.right)[0];
  const hand = arm?.children[0];
  const world = new THREE.Vector3();
  hand?.getWorldPosition(world);
  return world;
}

describe("the rig", () => {
  it("turns the arms of the character built from the primitive shapes", () => {
    const model = buildCharacter(DEFAULT_LOOK);
    const left = named(model, ARM_GROUP.left);
    const right = named(model, ARM_GROUP.right);
    expect(left.length).toBeGreaterThan(0);
    expect(right.length).toBeGreaterThan(0);

    applyPose(model, poseFrame("wave", 0, "reduced"));
    for (const arm of left) expect(arm.rotation.z).toBe(0);
    for (const arm of right) expect(arm.rotation.z).toBeCloseTo(-2.1, 6);
  });

  it("turns the arms of the character built from the authored models", () => {
    const model = buildCharacter(look({ dresses: "sun-dress" }), assets);
    const left = named(model, ARM_GROUP.left);
    const right = named(model, ARM_GROUP.right);
    // The skin, the clothing and the dresses all carry an arm group.
    expect(left.length).toBeGreaterThan(1);
    expect(right.length).toBeGreaterThan(1);

    applyPose(model, poseFrame("wave", 0, "reduced"));
    for (const arm of right) expect(arm.rotation.z).toBeCloseTo(-2.1, 6);
    for (const arm of left) expect(arm.rotation.z).toBe(0);
  });

  it("holds the arm groups at the shoulder pivot", () => {
    const model = buildCharacter(DEFAULT_LOOK);
    for (const arm of named(model, ARM_GROUP.left)) {
      expect(arm.position.toArray()).toEqual([
        ARM_PIVOT.left.x,
        ARM_PIVOT.left.y,
        ARM_PIVOT.left.z,
      ]);
    }
    for (const arm of named(model, ARM_GROUP.right)) {
      expect(arm.position.toArray()).toEqual([
        ARM_PIVOT.right.x,
        ARM_PIVOT.right.y,
        ARM_PIVOT.right.z,
      ]);
    }
  });

  it("does not pile the frames up when the same frame is applied again and again", () => {
    const model = buildCharacter(DEFAULT_LOOK);
    const body = model.getObjectByName("body-scale") as THREE.Object3D;
    const baseScale = body.scale.y;
    const frame = poseFrame("neutral", 1.3, "full");
    for (let i = 0; i < 10; i++) applyPose(model, frame);
    expect(body.scale.y).toBeCloseTo(baseScale * frame.breath, 6);
    expect(body.position.y).toBeCloseTo(frame.bodyBob, 6);

    const eyes = model.getObjectByName(PART_NAME.eyes) as THREE.Object3D;
    const baseEyes = eyes.scale.y;
    expect(eyes.scale.y).toBeCloseTo(baseEyes * (1 - 0.9 * frame.blink), 6);
  });

  it("breathes with the body and blinks with the eyes", () => {
    const model = buildCharacter(DEFAULT_LOOK);
    const body = model.getObjectByName("body-scale") as THREE.Object3D;
    const eyes = model.getObjectByName(PART_NAME.eyes) as THREE.Object3D;
    const frame = poseFrame("neutral", 1, "full");
    applyPose(model, frame);
    expect(body.scale.y).toBeCloseTo(body.userData.baseScaleY * frame.breath, 6);
    expect(eyes.scale.y).toBeCloseTo(eyes.userData.baseScaleY * (1 - 0.9 * frame.blink), 6);
  });

  it("turns the head without moving or scaling it", () => {
    const model = buildCharacter(DEFAULT_LOOK);
    const head = model.getObjectByName("head-scale") as THREE.Object3D;
    const position = head.position.clone();
    const scale = head.scale.clone();
    const frame = poseFrame("neutral", 3, "full");
    applyPose(model, frame);
    expect(head.rotation.x).toBeCloseTo(frame.head.x, 6);
    expect(head.rotation.y).toBeCloseTo(frame.head.y, 6);
    expect(head.rotation.z).toBeCloseTo(frame.head.z, 6);
    expect(head.position.toArray()).toEqual(position.toArray());
    expect(head.scale.toArray()).toEqual(scale.toArray());
  });

  it("lifts the hand of the wave above the shoulder", () => {
    const model = buildCharacter(DEFAULT_LOOK);
    applyPose(model, poseFrame("wave", 0, "reduced"));
    const hand = rightHand(model);
    expect(hand.y).toBeGreaterThan(ARM_PIVOT.right.y);
    // The arm swings out to the character's own right, which is -x.
    expect(hand.x).toBeLessThan(ARM_PIVOT.right.x);
  });

  it("brings the hand of the thinking pose up to the chin", () => {
    const model = buildCharacter(DEFAULT_LOOK);
    applyPose(model, poseFrame("think", 0, "reduced"));
    const hand = rightHand(model);
    // The chin sits at about 2.05, so the hand is up in front of the face, across the body.
    expect(hand.y).toBeGreaterThan(ARM_PIVOT.right.y);
    expect(hand.z).toBeGreaterThan(0.3);
    expect(hand.x).toBeGreaterThan(0);
  });

  it("puts the authored arms where the primitive arms are", () => {
    const primitive = buildCharacter(DEFAULT_LOOK);
    const authored = buildCharacter(DEFAULT_LOOK, assets);
    const hand = (model: THREE.Object3D) =>
      rightHand(model)
        .toArray()
        .map((n) => +n.toFixed(3));
    expect(hand(authored)).toEqual(hand(primitive));
    expect(hand(primitive)).toEqual([-0.62, 0.92, 0]);
  });
});
