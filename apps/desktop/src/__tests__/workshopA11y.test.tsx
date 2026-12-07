import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { App } from "../App";
import { ContextLostNotice } from "../components/CharacterStage";
import { resetApi } from "./mockApi";

vi.mock("../api", async () => ({ commands: (await import("./mockApi")).api }));

beforeEach(() => {
  localStorage.clear();
  resetApi();
  // jsdom has no WebGL: the workshop shows its fallback, which is what these tests read.
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

async function openWorkshop(user: ReturnType<typeof userEvent.setup>) {
  render(<App />);
  await user.click(screen.getByRole("button", { name: "Workshop" }));
  await screen.findByRole("heading", { level: 1, name: "Character Workshop" });
}

/** The live region that reads the changes out loud. */
function announcement(): string {
  return screen.getByRole("status").textContent ?? "";
}

describe("workshop announcements", () => {
  it("says nothing on the first render", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);
    expect(announcement()).toBe("");
    // The region stays out of sight.
    expect(screen.getByRole("status").className).toContain("sr-only");
  });

  it("reads out the option that was picked", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    await user.click(screen.getByRole("tab", { name: "Hair" }));
    await user.click(screen.getByRole("radio", { name: "Coral puff" }));
    expect(announcement()).toBe("Hair: Coral puff");
  });

  it("reads out the colour that was picked", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    await user.click(screen.getByRole("tab", { name: "Hair" }));
    const group = screen.getByRole("radiogroup", { name: "Hair colour" });
    await user.click(within(group).getByRole("radio", { name: /^Berry/ }));
    expect(announcement()).toBe("Hair colour: Berry");
  });

  it("reads out the preview pose", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    const group = screen.getByRole("radiogroup", { name: "Preview pose" });
    await user.click(within(group).getByRole("radio", { name: "Wave" }));
    expect(announcement()).toBe("Preview pose: Wave");
  });

  it("reads out the undo", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    await user.click(screen.getByRole("tab", { name: "Hair" }));
    await user.click(screen.getByRole("radio", { name: "Coral puff" }));

    await user.click(screen.getByRole("button", { name: /undo/i }));
    expect(announcement()).toBe("Undone");
  });

  it("reads out a repeated message again", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    await user.click(screen.getByRole("tab", { name: "Hair" }));
    await user.click(screen.getByRole("radio", { name: "Coral puff" }));
    await user.click(screen.getByRole("radio", { name: "Cocoa crop" }));
    const undo = screen.getByRole("button", { name: /undo/i });
    await user.click(undo);
    const first = announcement();
    await user.click(undo);
    // The text changes, so the live region reads it out again.
    expect(announcement()).not.toBe(first);
    expect(announcement().trim()).toBe("Undone");
  });

  it("reads out the reset", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    await user.click(screen.getByRole("tab", { name: "Hair" }));
    await user.click(screen.getByRole("radio", { name: "Coral puff" }));
    await user.click(screen.getByRole("button", { name: /reset/i }));
    expect(announcement()).toBe("Reset to the default look");
  });
});

describe("workshop preview without WebGL", () => {
  it("shows the look as text", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    expect(screen.getByRole("alert").textContent).toContain("3D preview needs WebGL");
    const summary = within(screen.getByRole("list"));
    expect(summary.getByText("Body: Regular")).toBeTruthy();
    expect(summary.getByText("Hair: Cocoa crop")).toBeTruthy();
  });

  it("follows the look", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    await user.click(screen.getByRole("tab", { name: "Hair" }));
    await user.click(screen.getByRole("radio", { name: "Coral puff" }));
    expect(within(screen.getByRole("list")).getByText("Hair: Coral puff")).toBeTruthy();
  });
});

describe("workshop preview keyboard", () => {
  it("is a focusable region that says how to move the camera", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    const preview = screen.getByRole("img", { name: /3D preview of your character/ });
    expect(preview.getAttribute("tabindex")).toBe("0");
    expect(preview.getAttribute("aria-label")).toContain("arrow keys");
    preview.focus();
    expect(document.activeElement).toBe(preview);
  });

  it("takes the camera keys and leaves the other ones alone", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    const preview = screen.getByRole("img", { name: /3D preview of your character/ });
    const camera = new KeyboardEvent("keydown", {
      key: "ArrowLeft",
      bubbles: true,
      cancelable: true,
    });
    preview.dispatchEvent(camera);
    expect(camera.defaultPrevented).toBe(true);

    const other = new KeyboardEvent("keydown", { key: "a", bubbles: true, cancelable: true });
    preview.dispatchEvent(other);
    expect(other.defaultPrevented).toBe(false);
  });

  it("gives every view button a name", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    for (const name of ["Rotate left", "Zoom in", "Recenter view", "Zoom out", "Rotate right"]) {
      expect(screen.getByRole("button", { name })).toBeTruthy();
    }
  });

  it("says that the preview paused when the graphics device is reset", () => {
    render(<ContextLostNotice />);
    expect(screen.getByRole("status").textContent).toContain(
      "The 3D preview paused because the graphics device was reset.",
    );
  });
});
