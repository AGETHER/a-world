// Character Workshop (CHW-9a): how the keyboard drives the 3D preview and how the preview
// reacts when the graphics device is reset.
//
// No three.js and no state of its own: the mapping and the graphics events are plain data,
// so they can be tested without a graphics context. The one helper that touches the DOM
// only listens to the events of a canvas.

/** What a key press on the 3D preview does to the camera. */
export type StageAction = "left" | "right" | "up" | "down" | "zoomIn" | "zoomOut" | "reset";

/**
 * The action of a key on the 3D preview. Arrow keys turn and tilt the camera, `+` and `-`
 * zoom it, and `Home` puts it back where it started. Every other key is left alone, so the
 * page keeps its normal keyboard behaviour.
 */
export function stageKeyAction(key: string): StageAction | null {
  switch (key) {
    case "ArrowLeft":
      return "left";
    case "ArrowRight":
      return "right";
    case "ArrowUp":
      return "up";
    case "ArrowDown":
      return "down";
    case "+":
    case "=":
      return "zoomIn";
    case "-":
    case "_":
      return "zoomOut";
    case "Home":
      return "reset";
    default:
      return null;
  }
}

/** The event the browser sends when the graphics context is lost or comes back. */
export type StageEvent = "contextlost" | "contextrestored";

/** The state of the 3D preview that follows a graphics event. */
export interface StageState {
  /** True while the graphics context is lost: the preview cannot be drawn. */
  lost: boolean;
  /** Bumped when the character has to be rebuilt, after the context came back. */
  build: number;
}

/** The state of a preview whose context is alive. */
export const INITIAL_STAGE: StageState = { lost: false, build: 0 };

/**
 * The state after a graphics event: a lost context pauses the preview, and a restored one
 * asks for the character (and its materials) to be built again.
 */
export function stageState(state: StageState, event: StageEvent): StageState {
  if (event === "contextlost") return { ...state, lost: true };
  return { ...state, lost: false, build: state.build + 1 };
}

/**
 * Watches the graphics context of a canvas. A lost context is cancelled, because a browser
 * only restores a context whose event was cancelled. Both events are reported. Call the
 * returned function to stop watching.
 */
export function watchContext(
  element: HTMLElement,
  onEvent: (event: StageEvent) => void,
): () => void {
  const onLost = (event: Event) => {
    event.preventDefault();
    onEvent("contextlost");
  };
  const onRestored = () => onEvent("contextrestored");
  element.addEventListener("webglcontextlost", onLost);
  element.addEventListener("webglcontextrestored", onRestored);
  return () => {
    element.removeEventListener("webglcontextlost", onLost);
    element.removeEventListener("webglcontextrestored", onRestored);
  };
}

/** Nothing is drawn while the page is hidden: the preview waits for the user to come back. */
export function stageIsVisible(visibilityState: string): boolean {
  return visibilityState === "visible";
}
