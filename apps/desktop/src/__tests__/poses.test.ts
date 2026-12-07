import { describe, expect, it } from "vitest";

import { POSES, clampDelta, poseFrame } from "../lib/poses";

describe("preview poses", () => {
  it("offers the neutral, the wave and the thinking pose", () => {
    expect(POSES).toEqual([
      { id: "neutral", label: "Neutral" },
      { id: "wave", label: "Wave" },
      { id: "think", label: "Thinking" },
    ]);
  });

  it("stands completely still with reduced motion", () => {
    const rest = poseFrame("neutral", 0, "reduced");
    expect(rest).toEqual({
      armLeft: { x: 0, y: 0, z: 0 },
      armRight: { x: 0, y: 0, z: 0 },
      head: { x: 0, y: 0, z: 0 },
      bodyBob: 0,
      breath: 1,
      blink: 0,
    });
  });

  it("does not depend on the time with reduced motion", () => {
    for (const pose of POSES.map((p) => p.id)) {
      const first = poseFrame(pose, 0, "reduced");
      const later = poseFrame(pose, 123.456, "reduced");
      expect(later).toEqual(first);
    }
  });

  it("keeps the raised arm of the wave and of the thinking pose with reduced motion", () => {
    const wave = poseFrame("wave", 0, "reduced");
    expect(wave.armRight.z).toBeLessThan(-1);
    const think = poseFrame("think", 0, "reduced");
    expect(think.armRight.z).toBeGreaterThan(1);
    expect(think.head.z).not.toBe(0);
  });
});

describe("the idle animation", () => {
  it("breathes gently, in a slow and bounded rhythm", () => {
    let lowest = Infinity;
    let highest = -Infinity;
    for (let t = 0; t < 20; t += 0.01) {
      const frame = poseFrame("neutral", t, "full");
      lowest = Math.min(lowest, frame.breath);
      highest = Math.max(highest, frame.breath);
    }
    expect(lowest).toBeGreaterThanOrEqual(0.988);
    expect(highest).toBeLessThanOrEqual(1.012);
    expect(highest - lowest).toBeCloseTo(0.024, 3);
    // A quarter of a hertz: the same breath four seconds later.
    expect(poseFrame("neutral", 4, "full").breath).toBeCloseTo(
      poseFrame("neutral", 0, "full").breath,
      6,
    );
    expect(poseFrame("neutral", 1, "full").breath).not.toBeCloseTo(
      poseFrame("neutral", 0, "full").breath,
      3,
    );
  });

  it("keeps the bob of the body small", () => {
    for (let t = 0; t < 10; t += 0.05) {
      const frame = poseFrame("neutral", t, "full");
      expect(Math.abs(frame.bodyBob)).toBeLessThanOrEqual(0.01);
    }
  });

  it("blinks now and then, and never more than closed", () => {
    let closed = 0;
    for (let t = 0; t < 10; t += 0.01) {
      const frame = poseFrame("neutral", t, "full");
      expect(frame.blink).toBeGreaterThanOrEqual(0);
      expect(frame.blink).toBeLessThanOrEqual(1);
      if (frame.blink > 0.99) closed += 1;
    }
    // At least one full blink in ten seconds.
    expect(closed).toBeGreaterThan(0);
    // The eyes are open most of the time.
    expect(poseFrame("neutral", 0, "full").blink).toBe(0);
  });

  it("turns the head slowly and only a little", () => {
    let widest = 0;
    for (let t = 0; t < 30; t += 0.05) {
      const frame = poseFrame("neutral", t, "full");
      widest = Math.max(widest, Math.abs(frame.head.y));
      expect(Math.abs(frame.head.x)).toBeLessThanOrEqual(0.12);
    }
    expect(widest).toBeGreaterThan(0.1);
    expect(widest).toBeLessThanOrEqual(0.12);
  });

  it("swings the raised arm of the wave", () => {
    const angles = [0, 0.3, 0.6].map((t) => poseFrame("wave", t, "full").armRight.z);
    expect(new Set(angles.map((a) => a.toFixed(3))).size).toBe(3);
    for (const angle of angles) expect(angle).toBeLessThan(-1.5);
  });

  it("holds the hand of the thinking pose near the chin", () => {
    const frame = poseFrame("think", 0, "full");
    expect(frame.armRight.z).toBeGreaterThan(1);
    expect(frame.head.z).toBeGreaterThan(0);
  });
});

describe("clampDelta", () => {
  it("keeps the delta inside a tenth of a second", () => {
    expect(clampDelta(0.016)).toBeCloseTo(0.016, 6);
    expect(clampDelta(5)).toBe(0.1);
    expect(clampDelta(0)).toBe(0);
    expect(clampDelta(-1)).toBe(0);
    expect(clampDelta(Number.NaN)).toBe(0);
  });
});
