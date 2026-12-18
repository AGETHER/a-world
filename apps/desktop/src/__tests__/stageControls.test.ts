import { describe, expect, it } from "vitest";

import {
  INITIAL_STAGE,
  stageIsVisible,
  stageKeyAction,
  stageState,
  watchContext,
} from "../lib/stageControls";

describe("stage keys", () => {
  it("turns and tilts the camera with the arrow keys", () => {
    expect(stageKeyAction("ArrowLeft")).toBe("left");
    expect(stageKeyAction("ArrowRight")).toBe("right");
    expect(stageKeyAction("ArrowUp")).toBe("up");
    expect(stageKeyAction("ArrowDown")).toBe("down");
  });

  it("zooms with plus and minus", () => {
    expect(stageKeyAction("+")).toBe("zoomIn");
    expect(stageKeyAction("=")).toBe("zoomIn");
    expect(stageKeyAction("-")).toBe("zoomOut");
    expect(stageKeyAction("_")).toBe("zoomOut");
  });

  it("resets the camera with Home", () => {
    expect(stageKeyAction("Home")).toBe("reset");
  });

  it("leaves every other key to the page", () => {
    for (const key of ["a", "A", "Tab", "Enter", " ", "End", "PageUp", "ArrowLeft "]) {
      expect(stageKeyAction(key)).toBeNull();
    }
  });
});

describe("stage graphics events", () => {
  it("pauses the preview when the context is lost", () => {
    const lost = stageState(INITIAL_STAGE, "contextlost");
    expect(lost.lost).toBe(true);
    // Nothing has to be built again while the context is gone.
    expect(lost.build).toBe(0);
  });

  it("asks for a new build when the context comes back", () => {
    const lost = stageState(INITIAL_STAGE, "contextlost");
    const restored = stageState(lost, "contextrestored");
    expect(restored.lost).toBe(false);
    expect(restored.build).toBe(1);
  });

  it("keeps the state of a live preview", () => {
    expect(INITIAL_STAGE).toEqual({ lost: false, build: 0 });
    expect(stageState(INITIAL_STAGE, "contextlost")).not.toBe(INITIAL_STAGE);
  });
});

describe("stage visibility", () => {
  it("draws only while the page is visible", () => {
    expect(stageIsVisible("visible")).toBe(true);
    expect(stageIsVisible("hidden")).toBe(false);
    expect(stageIsVisible("prerender")).toBe(false);
  });
});

describe("stage graphics context", () => {
  it("cancels a lost context, so the browser can restore it", () => {
    const canvas = document.createElement("canvas");
    const events: string[] = [];
    const stop = watchContext(canvas, (event) => events.push(event));

    const lost = new Event("webglcontextlost", { cancelable: true });
    canvas.dispatchEvent(lost);
    expect(lost.defaultPrevented).toBe(true);
    expect(events).toEqual(["contextlost"]);

    canvas.dispatchEvent(new Event("webglcontextrestored"));
    expect(events).toEqual(["contextlost", "contextrestored"]);

    stop();
    canvas.dispatchEvent(new Event("webglcontextlost", { cancelable: true }));
    expect(events).toHaveLength(2);
  });
});
