// Character Workshop (CHW-6): the idle animation and the preview poses.
//
// Pure numbers: no DOM, no three.js, no clock of its own. The caller passes the time in
// seconds, so the same frame can be replayed, tested and compared.

export const POSES = [
  { id: "neutral", label: "Neutral" },
  { id: "wave", label: "Wave" },
  { id: "think", label: "Thinking" },
] as const;

export type PoseId = (typeof POSES)[number]["id"];

/** A rotation in radians, around the x, y and z axes. */
export interface PoseEuler {
  x: number;
  y: number;
  z: number;
}

/** One frame of the idle animation: what the rig has to put on the character. */
export interface PoseFrame {
  /** The rotation of the character's left arm, in radians. */
  armLeft: PoseEuler;
  /** The rotation of the character's right arm, in radians. */
  armRight: PoseEuler;
  /** The rotation of the head, in radians. */
  head: PoseEuler;
  /** The vertical offset of the body, in body-frame units. */
  bodyBob: number;
  /** The scale of the body along y, around 1. */
  breath: number;
  /** How closed the eyes are: 0 open, 1 closed. */
  blink: number;
}

/** Breathing: a quarter of a hertz, a 1.2 % scale. */
const BREATH_HZ = 0.25;
const BREATH_SCALE = 0.012;
/** The bob of the body: a few millimetres, in step with the breathing. */
const BODY_BOB = 0.004;
/** The blink: every 4.2 seconds, closed for 0.16 of them. */
const BLINK_PERIOD = 4.2;
const BLINK_LENGTH = 0.16;
/** The slow head turn of the idle animation. */
const HEAD_PERIOD = 11;
const HEAD_TURN = 0.12;
/** The wave of the raised right arm. */
const WAVE_PERIOD = 1.1;
const WAVE_SWING = 0.22;

/** The right arm raised in a wave; the swing is added to it. */
const WAVE_ARM: PoseEuler = { x: 0.2, y: 0, z: -2.1 };
/** The right hand brought in front of the chin: the arm crosses the body and reaches forward. */
const THINK_ARM: PoseEuler = { x: 1.46, y: 0, z: 2.081 };
/** The head of the thinking pose: tilted towards the hand. */
const THINK_HEAD: PoseEuler = { x: 0.04, y: -0.2, z: 0.22 };

/** The largest frame delta the animation accepts, in seconds. */
export const MAX_DELTA = 0.1;

/** Clamps a frame delta to [0, 0.1] seconds, so a stalled tab cannot jump the animation. */
export function clampDelta(dtSeconds: number): number {
  if (!Number.isFinite(dtSeconds) || dtSeconds <= 0) return 0;
  return Math.min(dtSeconds, MAX_DELTA);
}

/** How closed the eyes are at this time: open, except for a short blink every 4.2 seconds. */
function blinkAt(time: number): number {
  const phase = ((time % BLINK_PERIOD) + BLINK_PERIOD) % BLINK_PERIOD;
  if (phase > BLINK_LENGTH) return 0;
  return Math.sin((Math.PI * phase) / BLINK_LENGTH);
}

/** The pose as it stands still: the raised arm of the wave and of the thinking pose. */
function stillPose(pose: PoseId): PoseFrame {
  const frame: PoseFrame = {
    armLeft: { x: 0, y: 0, z: 0 },
    armRight: { x: 0, y: 0, z: 0 },
    head: { x: 0, y: 0, z: 0 },
    bodyBob: 0,
    breath: 1,
    blink: 0,
  };
  if (pose === "wave") frame.armRight = { ...WAVE_ARM };
  if (pose === "think") {
    frame.armRight = { ...THINK_ARM };
    frame.head = { ...THINK_HEAD };
  }
  return frame;
}

/**
 * The frame of a pose at a given time. With `motion` "reduced" the pose stands still: no
 * breathing, no blinking, no head turn and no wave, only the pose itself.
 */
export function poseFrame(
  pose: PoseId,
  timeSeconds: number,
  motion: "full" | "reduced",
): PoseFrame {
  if (motion === "reduced") return stillPose(pose);

  const time = Number.isFinite(timeSeconds) ? timeSeconds : 0;
  const wave = Math.sin((2 * Math.PI * time) / WAVE_PERIOD);
  const swing = 2 * Math.PI * BREATH_HZ * time;

  const frame: PoseFrame = {
    armLeft: { x: 0, y: 0, z: 0 },
    armRight: { x: 0, y: 0, z: 0 },
    head: { x: 0, y: 0, z: 0 },
    bodyBob: BODY_BOB * Math.sin(swing),
    breath: 1 + BREATH_SCALE * Math.sin(swing),
    blink: blinkAt(time),
  };

  // The slow head turn of the idle animation.
  frame.head.y += HEAD_TURN * Math.sin((2 * Math.PI * time) / HEAD_PERIOD);
  frame.head.x += HEAD_TURN * 0.3 * Math.sin((2 * Math.PI * time) / (HEAD_PERIOD * 0.7));

  if (pose === "wave") {
    frame.armRight = {
      x: WAVE_ARM.x,
      y: WAVE_ARM.y,
      z: WAVE_ARM.z + WAVE_SWING * wave,
    };
  }
  if (pose === "think") {
    frame.armRight = { ...THINK_ARM };
    frame.head.x += THINK_HEAD.x;
    frame.head.y += THINK_HEAD.y;
    frame.head.z += THINK_HEAD.z;
  }
  return frame;
}
