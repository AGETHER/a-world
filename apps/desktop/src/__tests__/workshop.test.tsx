import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import * as THREE from "three";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { App } from "../App";
import { LOOK_STORAGE_KEY } from "../lib/lookStore";
import { PART_NAME, buildCharacter, disposeCharacter } from "../lib/characterModel";
import {
  CATEGORIES,
  DEFAULT_LOOK,
  HISTORY_LIMIT,
  NONE,
  OPTIONS,
  colourOf,
  describeLook,
  initialWorkshop,
  optionFor,
  workshopReducer,
  type Look,
} from "../lib/workshop";
import { resetApi } from "./mockApi";

vi.mock("../api", async () => ({ commands: (await import("./mockApi")).api }));

beforeEach(() => {
  localStorage.clear();
  resetApi();
  // jsdom has no WebGL: pin the answer so the fallback path is deterministic and quiet.
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function lookWith(patch: Partial<Look>): Look {
  return { ...DEFAULT_LOOK, ...patch };
}

function isDisabled(element: HTMLElement): boolean {
  return element.getAttribute("disabled") !== null;
}

describe("workshop reducer", () => {
  it("applies the option and keeps the previous look in the history", () => {
    const next = workshopReducer(initialWorkshop, {
      type: "select",
      category: "hair",
      id: "puff-coral",
    });
    expect(next.look.hair).toBe("puff-coral");
    expect(next.past).toEqual([DEFAULT_LOOK]);
    // The previous state is never mutated in place.
    expect(initialWorkshop.look.hair).toBe(DEFAULT_LOOK.hair);
    expect(initialWorkshop.past).toHaveLength(0);
  });

  it("ignores selecting the option that is already active", () => {
    const same = workshopReducer(initialWorkshop, {
      type: "select",
      category: "hair",
      id: DEFAULT_LOOK.hair,
    });
    expect(same).toBe(initialWorkshop);
  });

  it("ignores an unknown option id", () => {
    const same = workshopReducer(initialWorkshop, {
      type: "select",
      category: "hair",
      id: "not-an-option",
    });
    expect(same).toBe(initialWorkshop);
  });

  it("takes a dress off when clothing is picked, and keeps the clothing under a dress", () => {
    const dressed = workshopReducer(initialWorkshop, {
      type: "select",
      category: "dresses",
      id: "sun-dress",
    });
    expect(dressed.look.dresses).toBe("sun-dress");
    expect(dressed.look.clothing).toBe(DEFAULT_LOOK.clothing);

    const reclothed = workshopReducer(dressed, {
      type: "select",
      category: "clothing",
      id: "hoodie-sky",
    });
    expect(reclothed.look.clothing).toBe("hoodie-sky");
    expect(reclothed.look.dresses).toBe(NONE);
  });

  it("undoes to the previous look and does nothing when the history is empty", () => {
    const changed = workshopReducer(initialWorkshop, {
      type: "select",
      category: "hair",
      id: "puff-coral",
    });
    const undone = workshopReducer(changed, { type: "undo" });
    expect(undone.look).toEqual(DEFAULT_LOOK);
    expect(undone.past).toHaveLength(0);
    expect(workshopReducer(initialWorkshop, { type: "undo" })).toBe(initialWorkshop);
  });

  it("resets to the default look and the reset itself can be undone", () => {
    const changed = workshopReducer(initialWorkshop, {
      type: "select",
      category: "hair",
      id: "puff-coral",
    });
    const reset = workshopReducer(changed, { type: "reset" });
    expect(reset.look).toEqual(DEFAULT_LOOK);
    expect(workshopReducer(reset, { type: "undo" }).look.hair).toBe("puff-coral");
  });

  it("caps the history", () => {
    let state = initialWorkshop;
    for (let i = 0; i < HISTORY_LIMIT + 10; i++) {
      state = workshopReducer(state, {
        type: "select",
        category: "hair",
        id: i % 2 === 0 ? "puff-coral" : "bob-mint",
      });
    }
    expect(state.past).toHaveLength(HISTORY_LIMIT);
  });

  it("offers options for every category, with unique ids and a valid default", () => {
    for (const { id } of CATEGORIES) {
      const list = OPTIONS[id];
      expect(list.length).toBeGreaterThan(0);
      expect(new Set(list.map((option) => option.id)).size).toBe(list.length);
      expect(list.some((option) => option.id === DEFAULT_LOOK[id])).toBe(true);
    }
    expect(CATEGORIES).toHaveLength(13);
  });

  it("falls back to the first option of the category for an unknown id", () => {
    expect(optionFor("hair", "not-an-option").id).toBe("crop-cocoa");
  });

  it("selects the body, face and skin options", () => {
    const sturdy = workshopReducer(initialWorkshop, {
      type: "select",
      category: "body",
      id: "body-sturdy",
    });
    expect(sturdy.look.body).toBe("body-sturdy");

    const long = workshopReducer(sturdy, {
      type: "select",
      category: "face",
      id: "face-long",
    });
    expect(long.look.face).toBe("face-long");

    const darker = workshopReducer(long, {
      type: "select",
      category: "skin",
      id: "skin-espresso",
    });
    expect(darker.look.skin).toBe("skin-espresso");
    expect(darker.past).toHaveLength(3);

    // Undo walks back through the new categories too.
    expect(workshopReducer(darker, { type: "undo" }).look.skin).toBe("skin-sand");
  });
});

describe("workshop colours", () => {
  const set = (category: "hair" | "shoes", hex: string) =>
    ({ type: "setColour", category, hex }) as const;

  it("sets a valid custom colour, normalised, and keeps the previous look", () => {
    const next = workshopReducer(initialWorkshop, set("hair", "#E75"));
    expect(next.look.colours.hair).toBe("#ee7755");
    expect(next.past).toEqual([DEFAULT_LOOK]);
    expect(next.look).not.toBe(initialWorkshop.look);
  });

  it("ignores an invalid hex and an unchanged colour", () => {
    expect(workshopReducer(initialWorkshop, set("hair", "red"))).toBe(initialWorkshop);
    const once = workshopReducer(initialWorkshop, set("hair", "#123456"));
    expect(workshopReducer(once, set("hair", "#123456"))).toBe(once);
  });

  it("ignores a category that cannot be coloured", () => {
    const action = { type: "setColour", category: "skin", hex: "#123456" } as unknown as Parameters<
      typeof workshopReducer
    >[1];
    expect(workshopReducer(initialWorkshop, action)).toBe(initialWorkshop);
  });

  it("clears a custom colour back to the option's own colour", () => {
    const coloured = workshopReducer(initialWorkshop, set("hair", "#123456"));
    const cleared = workshopReducer(coloured, { type: "clearColour", category: "hair" });
    expect(cleared.look.colours).toEqual({});
    expect(colourOf(cleared.look, "hair")).toBe(optionFor("hair", DEFAULT_LOOK.hair).color);
    expect(workshopReducer(cleared, { type: "clearColour", category: "hair" })).toBe(cleared);
  });

  it("undoes and resets colours together with the options", () => {
    let state = workshopReducer(initialWorkshop, {
      type: "select",
      category: "hair",
      id: "puff-coral",
    });
    state = workshopReducer(state, set("hair", "#123456"));
    state = workshopReducer(state, { type: "undo" });
    expect(state.look.colours).toEqual({});
    expect(state.look.hair).toBe("puff-coral");

    state = workshopReducer(state, set("shoes", "#00ff00"));
    state = workshopReducer(state, { type: "reset" });
    expect(state.look).toEqual(DEFAULT_LOOK);
    state = workshopReducer(state, { type: "undo" });
    expect(state.look.colours.shoes).toBe("#00ff00");
  });

  it("keeps a custom colour when another style is picked", () => {
    let state = workshopReducer(initialWorkshop, set("hair", "#123456"));
    state = workshopReducer(state, { type: "select", category: "hair", id: "puff-coral" });
    expect(colourOf(state.look, "hair")).toBe("#123456");
  });
});

describe("look description", () => {
  it("lists every category with the label of its option", () => {
    const lines = describeLook(DEFAULT_LOOK);
    expect(lines).toHaveLength(CATEGORIES.length);
    expect(lines).toContain("Body: Regular");
    expect(lines).toContain("Face shape: Square");
    expect(lines).toContain("Hair: Cocoa crop");
  });

  it("follows the look", () => {
    const lines = describeLook(lookWith({ hair: "puff-coral", skin: "skin-espresso" }));
    expect(lines).toContain("Hair: Coral puff");
    expect(lines).toContain("Skin: Espresso");
  });

  it("falls back to the first option of a category for an unknown id", () => {
    expect(describeLook(lookWith({ hair: "not-an-option" }))).toContain("Hair: Cocoa crop");
  });

  it("holds plain text only", () => {
    for (const line of describeLook(DEFAULT_LOOK)) {
      expect(line).not.toContain("<");
      expect(line).toContain(": ");
    }
  });
});

describe("character model", () => {
  it("builds one part per category and records the chosen option on it", () => {
    const model = buildCharacter(DEFAULT_LOOK);
    expect(model.name).toBe("character");
    for (const { id } of CATEGORIES) {
      const part = model.getObjectByName(PART_NAME[id]);
      expect(part).toBeTruthy();
      expect(part?.userData.option).toBe(DEFAULT_LOOK[id]);
    }
  });

  it("hides the clothing under a dress", () => {
    const model = buildCharacter(lookWith({ dresses: "sun-dress" }));
    expect(model.getObjectByName(PART_NAME.clothing)?.children).toHaveLength(0);
    expect(model.getObjectByName(PART_NAME.dresses)?.children.length ?? 0).toBeGreaterThan(0);
  });

  it("leaves the beard empty when clean shaven", () => {
    const clean = buildCharacter(lookWith({ beard: NONE }));
    expect(clean.getObjectByName(PART_NAME.beard)?.children).toHaveLength(0);
    const bearded = buildCharacter(lookWith({ beard: "full-ginger" }));
    expect(bearded.getObjectByName(PART_NAME.beard)?.children.length ?? 0).toBeGreaterThan(0);
  });

  it("releases the GPU resources of the model", () => {
    const geometry = vi.spyOn(THREE.BufferGeometry.prototype, "dispose");
    const material = vi.spyOn(THREE.Material.prototype, "dispose");
    disposeCharacter(buildCharacter(DEFAULT_LOOK));
    expect(geometry).toHaveBeenCalled();
    expect(material).toHaveBeenCalled();
  });

  it("paints the skin with the chosen tone", () => {
    const model = buildCharacter(lookWith({ skin: "skin-espresso" }));
    const head = model.getObjectByName(PART_NAME.face)?.children[0] as THREE.Mesh;
    const material = head.material as THREE.MeshStandardMaterial;
    expect(material.color.getHexString()).toBe("4a2b20");

    const neck = model.getObjectByName(PART_NAME.skin)?.children[0] as THREE.Mesh;
    expect((neck.material as THREE.MeshStandardMaterial).color.getHexString()).not.toBe("4a2b20");
  });

  it("scales the body with the chosen body type", () => {
    const widthOf = (look: Look): number => {
      const bounds = new THREE.Box3().setFromObject(buildCharacter(look));
      return bounds.max.x - bounds.min.x;
    };
    const slim = widthOf(lookWith({ body: "body-slim" }));
    const regular = widthOf(lookWith({ body: "body-regular" }));
    const sturdy = widthOf(lookWith({ body: "body-sturdy" }));
    expect(slim).toBeLessThan(regular);
    expect(sturdy).toBeGreaterThan(regular);
  });

  it("builds the face parts of the chosen look", () => {
    const model = buildCharacter(lookWith({ eyes: "eyes-big", nose: "none", mouth: "mouth-grin" }));
    expect(model.getObjectByName(PART_NAME.eyes)?.children.length).toBeGreaterThan(0);
    expect(model.getObjectByName(PART_NAME.nose)?.children).toHaveLength(0);
    expect(model.getObjectByName(PART_NAME.mouth)?.children.length).toBeGreaterThan(0);
  });

  it("paints every visible skin surface with the chosen tone", () => {
    const coloursOf = (look: Look): string[] => {
      const found: string[] = [];
      buildCharacter(look).traverse((o) => {
        if (o instanceof THREE.Mesh) {
          found.push((o.material as THREE.MeshStandardMaterial).color.getHexString());
        }
      });
      return found;
    };

    const tee = coloursOf(lookWith({ skin: "skin-umber", clothing: "tee-green" }));
    expect(tee).toContain("9a6242");
    expect(tee).not.toContain("f5c9a0");

    const dressed = coloursOf(lookWith({ skin: "skin-umber", dresses: "sun-dress" }));
    expect(dressed).toContain("9a6242");
    expect(dressed).not.toContain("f5c9a0");
  });
});

describe("character model colours", () => {
  function colours(part: THREE.Object3D | undefined): string[] {
    const found: string[] = [];
    part?.traverse((o) => {
      if (o instanceof THREE.Mesh)
        found.push((o.material as THREE.MeshStandardMaterial).color.getHexString());
    });
    return found;
  }

  it("paints the hair, the clothing and the shoes in their custom colours", () => {
    const look = {
      ...DEFAULT_LOOK,
      colours: { hair: "#123456", clothing: "#abcdef", shoes: "#0f0f0f" },
    };
    const model = buildCharacter(look);
    expect(colours(model.getObjectByName(PART_NAME.hair))).toContain("123456");
    expect(colours(model.getObjectByName(PART_NAME.clothing))).toContain("abcdef");
    expect(colours(model.getObjectByName(PART_NAME.shoes))).toContain("0f0f0f");
    expect(model.getObjectByName(PART_NAME.hair)?.userData.colour).toBe("#123456");
  });

  it("uses the option's own colour without a custom colour", () => {
    const model = buildCharacter(DEFAULT_LOOK);
    const own = optionFor("hair", DEFAULT_LOOK.hair).color;
    expect(model.getObjectByName(PART_NAME.hair)?.userData.colour).toBe(own);
    expect(colours(model.getObjectByName(PART_NAME.hair))).toContain(own.slice(1));
  });
});

describe("workshop screen", () => {
  async function openWorkshop(user: ReturnType<typeof userEvent.setup>) {
    render(<App />);
    await user.click(screen.getByRole("button", { name: "Workshop" }));
    await screen.findByRole("heading", { level: 1, name: "Character Workshop" });
  }

  it("shows the nine panel tabs and starts on body", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    const tabs = screen.getAllByRole("tab");
    expect(tabs.map((tab) => tab.textContent)).toEqual([
      "Body",
      "Face",
      "Skin",
      "Hair",
      "Beard",
      "Clothing",
      "Dresses",
      "Shoes",
      "Accessories",
    ]);
    expect(screen.getByRole("tab", { name: "Body" }).getAttribute("aria-selected")).toBe("true");
  });

  it("shows the body, face and skin tabs", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    for (const name of ["Body", "Face", "Skin"]) {
      expect(screen.getByRole("tab", { name })).toBeTruthy();
    }
  });

  it("groups the face parts under the face tab", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    await user.click(screen.getByRole("tab", { name: "Face" }));
    const groups = screen.getAllByRole("radiogroup");
    expect(groups.map((group) => group.getAttribute("aria-label"))).toEqual([
      "Preview pose",
      "Face shape options",
      "Eyes options",
      "Brows options",
      "Nose options",
      "Mouth options",
    ]);
  });

  it("previews a pose without touching the look or the undo history", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    const group = screen.getByRole("radiogroup", { name: "Preview pose" });
    const neutral = within(group).getByRole("radio", { name: "Neutral" });
    const wave = within(group).getByRole("radio", { name: "Wave" });
    expect(neutral.getAttribute("aria-checked")).toBe("true");
    expect(wave.getAttribute("aria-checked")).toBe("false");

    await user.click(wave);
    expect(wave.getAttribute("aria-checked")).toBe("true");
    expect(neutral.getAttribute("aria-checked")).toBe("false");

    // The pose is only a preview: the look is untouched and the history stays empty.
    expect(isDisabled(screen.getByRole("button", { name: /undo/i }))).toBe(true);
    expect(localStorage.getItem(LOOK_STORAGE_KEY)).toBeNull();
  });

  it("moves through the preview poses with the arrow keys", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    const group = screen.getByRole("radiogroup", { name: "Preview pose" });
    const neutral = within(group).getByRole("radio", { name: "Neutral" });
    neutral.focus();
    await user.keyboard("{ArrowRight}");
    const wave = within(group).getByRole("radio", { name: "Wave" });
    expect(wave.getAttribute("aria-checked")).toBe("true");
    expect(document.activeElement).toBe(wave);

    await user.keyboard("{ArrowRight}");
    const think = within(group).getByRole("radio", { name: "Thinking" });
    expect(think.getAttribute("aria-checked")).toBe("true");

    await user.keyboard("{ArrowLeft}");
    expect(wave.getAttribute("aria-checked")).toBe("true");
  });

  it("keeps the other face parts when one of them is changed", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    await user.click(screen.getByRole("tab", { name: "Face" }));
    const bold = screen.getByRole("radio", { name: "Bold" });
    await user.click(bold);
    const big = screen.getByRole("radio", { name: "Big" });
    await user.click(big);

    expect(big.getAttribute("aria-checked")).toBe("true");
    expect(bold.getAttribute("aria-checked")).toBe("true");
  });

  it("falls back to a message when the device has no WebGL", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);
    expect(screen.getByRole("alert").textContent).toContain("3D preview needs WebGL");
  });

  it("switches category and applies the picked option", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    await user.click(screen.getByRole("tab", { name: "Beard" }));
    expect(screen.getByRole("radiogroup", { name: "Beard options" })).toBeTruthy();

    const ginger = screen.getByRole("radio", { name: "Ginger beard" });
    expect(ginger.getAttribute("aria-checked")).toBe("false");
    await user.click(ginger);
    expect(ginger.getAttribute("aria-checked")).toBe("true");
  });

  it("applies a body type and a skin tone", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    const sturdy = screen.getByRole("radio", { name: "Sturdy" });
    await user.click(sturdy);
    expect(sturdy.getAttribute("aria-checked")).toBe("true");

    await user.click(screen.getByRole("tab", { name: "Skin" }));
    const espresso = screen.getByRole("radio", { name: "Espresso" });
    await user.click(espresso);
    expect(espresso.getAttribute("aria-checked")).toBe("true");
  });

  it("moves to the next category with the arrow keys", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    screen.getByRole("tab", { name: "Body" }).focus();
    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "Face" }).getAttribute("aria-selected")).toBe("true");
    await user.keyboard("{ArrowLeft}");
    expect(screen.getByRole("tab", { name: "Body" }).getAttribute("aria-selected")).toBe("true");
  });

  it("undoes a change back to the previous option", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    const undo = screen.getByRole("button", { name: /undo/i });
    expect(isDisabled(undo)).toBe(true);

    await user.click(screen.getByRole("tab", { name: "Hair" }));
    await user.click(screen.getByRole("radio", { name: "Coral puff" }));
    expect(isDisabled(undo)).toBe(false);

    await user.click(undo);
    expect(screen.getByRole("radio", { name: "Cocoa crop" }).getAttribute("aria-checked")).toBe(
      "true",
    );
  });

  it("resets back to the default look", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    const reset = screen.getByRole("button", { name: /reset/i });
    expect(isDisabled(reset)).toBe(true);

    await user.click(screen.getByRole("tab", { name: "Hair" }));
    await user.click(screen.getByRole("radio", { name: "Coral puff" }));
    expect(isDisabled(reset)).toBe(false);

    await user.click(reset);
    expect(screen.getByRole("radio", { name: "Cocoa crop" }).getAttribute("aria-checked")).toBe(
      "true",
    );
  });

  it("opens the wizard with the look and says the look is saved", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    await user.click(screen.getByRole("button", { name: "Create an agent with this look" }));
    expect((await screen.findByRole("heading", { level: 1 })).textContent).toBe(
      "Where does your agent think?",
    );

    await user.click(screen.getByRole("button", { name: "Workshop" }));
    await screen.findByRole("heading", { level: 1, name: "Character Workshop" });
    const kept = screen.getByText(/Look saved on this device/);
    expect(kept.textContent).toContain("Cocoa crop");
  });

  it("keeps the look when the user leaves the workshop and comes back", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);

    await user.click(screen.getByRole("tab", { name: "Hair" }));
    await user.click(screen.getByRole("radio", { name: "Coral puff" }));
    await user.click(screen.getByRole("button", { name: "Agents" }));
    await user.click(screen.getByRole("button", { name: "Workshop" }));

    await user.click(screen.getByRole("tab", { name: "Hair" }));
    expect(screen.getByRole("radio", { name: "Coral puff" }).getAttribute("aria-checked")).toBe(
      "true",
    );
  });

  it("restores the saved look after the app restarts", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);
    await user.click(screen.getByRole("tab", { name: "Hair" }));
    await user.click(screen.getByRole("radio", { name: "Coral puff" }));
    cleanup();

    await openWorkshop(user);
    await user.click(screen.getByRole("tab", { name: "Hair" }));
    expect(screen.getByRole("radio", { name: "Coral puff" }).getAttribute("aria-checked")).toBe(
      "true",
    );
    // Undo history is for the session only.
    expect(isDisabled(screen.getByRole("button", { name: /undo/i }))).toBe(true);
  });

  it("does not write the look before the user changes it", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);
    expect(localStorage.getItem(LOOK_STORAGE_KEY)).toBeNull();
  });

  it("never overwrites an unreadable record that could not be backed up", async () => {
    localStorage.setItem(LOOK_STORAGE_KEY, "{not json");
    const setItem = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("QuotaExceededError");
    });
    const user = userEvent.setup();
    await openWorkshop(user);
    setItem.mockRestore();
    await user.click(screen.getByRole("tab", { name: "Hair" }));
    await user.click(screen.getByRole("radio", { name: "Coral puff" }));
    expect(localStorage.getItem(LOOK_STORAGE_KEY)).toBe("{not json");
    expect(screen.getByText(/Could not save on this device/)).toBeTruthy();
  });

  it("says so when the look cannot be saved", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("QuotaExceededError");
    });
    await user.click(screen.getByRole("tab", { name: "Hair" }));
    await user.click(screen.getByRole("radio", { name: "Coral puff" }));
    expect(screen.getByText(/Could not save on this device/)).toBeTruthy();
    expect(screen.queryByText(/Look saved on this device/)).toBeNull();
  });

  it("picks a palette colour for the hair and can go back to the default", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);
    await user.click(screen.getByRole("tab", { name: "Hair" }));

    const group = screen.getByRole("radiogroup", { name: "Hair colour" });
    const coral = within(group).getByRole("radio", { name: /^Coral/ });
    await user.click(coral);
    expect(coral.getAttribute("aria-checked")).toBe("true");
    expect(
      within(group)
        .getByRole("radio", { name: /^Default/ })
        .getAttribute("aria-checked"),
    ).toBe("false");

    await user.click(within(group).getByRole("radio", { name: /^Default/ }));
    expect(coral.getAttribute("aria-checked")).toBe("false");
  });

  it("moves through the palette with the arrow keys", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);
    await user.click(screen.getByRole("tab", { name: "Shoes" }));
    const group = screen.getByRole("radiogroup", { name: "Shoes colour" });
    const first = within(group).getByRole("radio", { name: /^Default/ });
    first.focus();
    await user.keyboard("{ArrowRight}");
    const ink = within(group).getByRole("radio", { name: /^Ink/ });
    expect(ink.getAttribute("aria-checked")).toBe("true");
    expect(document.activeElement).toBe(ink);
  });

  it("applies a custom hex colour and rejects an invalid one", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);
    await user.click(screen.getByRole("tab", { name: "Clothing" }));
    const field = screen.getByLabelText("Custom hex colour");

    await user.type(field, "blue{Enter}");
    expect(screen.getByText(/Use a hex colour/).getAttribute("role")).toBe("alert");
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect(isDisabled(screen.getByRole("button", { name: /undo/i }))).toBe(true);

    await user.clear(field);
    await user.type(field, "#ABC");
    await user.click(screen.getByRole("button", { name: "Apply" }));
    expect(screen.queryByText(/Use a hex colour/)).toBeNull();
    const custom = within(screen.getByRole("radiogroup", { name: "Clothing colour" })).getByRole(
      "radio",
      { name: "Custom (#aabbcc)" },
    );
    expect(custom.getAttribute("aria-checked")).toBe("true");
    expect(isDisabled(screen.getByRole("button", { name: /undo/i }))).toBe(false);
  });

  it("restores a custom colour after the app restarts", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);
    await user.click(screen.getByRole("tab", { name: "Hair" }));
    await user.click(
      within(screen.getByRole("radiogroup", { name: "Hair colour" })).getByRole("radio", {
        name: /^Berry/,
      }),
    );
    cleanup();

    await openWorkshop(user);
    await user.click(screen.getByRole("tab", { name: "Hair" }));
    expect(
      within(screen.getByRole("radiogroup", { name: "Hair colour" }))
        .getByRole("radio", { name: /^Berry/ })
        .getAttribute("aria-checked"),
    ).toBe("true");
  });

  it("does not bring back an unapplied hex draft after a swatch is picked", async () => {
    const user = userEvent.setup();
    await openWorkshop(user);
    await user.click(screen.getByRole("tab", { name: "Hair" }));
    const field = screen.getByLabelText("Custom hex colour");
    const group = screen.getByRole("radiogroup", { name: "Hair colour" });

    await user.type(field, "blue");
    await user.click(screen.getByRole("button", { name: "Apply" }));
    expect(screen.getByText(/Use a hex colour/)).toBeTruthy();

    await user.click(within(group).getByRole("radio", { name: /^Coral/ }));
    await user.click(within(group).getByRole("radio", { name: /^Default/ }));
    expect((field as HTMLInputElement).value).toBe("");
    expect(screen.queryByText(/Use a hex colour/)).toBeNull();
  });
});
