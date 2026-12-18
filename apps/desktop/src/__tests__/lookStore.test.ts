import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  LOOK_BACKUP_KEY,
  LOOK_SCHEMA_VERSION,
  LOOK_STORAGE_KEY,
  loadLook,
  parseLook,
  saveLook,
  toStoredLook,
} from "../lib/lookStore";
import { CATEGORIES, DEFAULT_LOOK, NONE, type Look } from "../lib/workshop";

function lookWith(patch: Partial<Look>): Look {
  return { ...DEFAULT_LOOK, ...patch };
}

beforeEach(() => localStorage.clear());

function backups(): string[] {
  return Object.keys(localStorage)
    .filter((k) => k.startsWith(`${LOOK_BACKUP_KEY}.`))
    .map((k) => localStorage.getItem(k) ?? "");
}

describe("look record", () => {
  it("round-trips a look through storage", () => {
    const look = lookWith({ hair: "puff-coral", skin: "skin-umber", beard: NONE });
    expect(saveLook(look, {}, localStorage)).toBe(true);

    const loaded = loadLook(localStorage);
    expect(loaded.look).toEqual(look);
    expect(loaded.fellBack).toEqual([]);
    expect(backups()).toEqual([]);
  });

  it("writes a versioned record with every category", () => {
    const stored = toStoredLook(DEFAULT_LOOK);
    expect(stored.version).toBe(LOOK_SCHEMA_VERSION);
    expect(Object.keys(stored.look).sort()).toEqual(CATEGORIES.map(({ id }) => id).sort());
  });

  it("loads the default look when nothing is saved", () => {
    expect(loadLook(localStorage).look).toEqual(DEFAULT_LOOK);
  });

  it("falls back per category for removed option ids and keeps the rest", () => {
    const loaded = parseLook({
      version: 1,
      look: { ...DEFAULT_LOOK, hair: "puff-coral", shoes: "shoe-that-was-removed", eyes: 7 },
    });
    expect(loaded?.look.hair).toBe("puff-coral");
    expect(loaded?.look.shoes).toBe(DEFAULT_LOOK.shoes);
    expect(loaded?.look.eyes).toBe(DEFAULT_LOOK.eyes);
    expect(loaded?.fellBack).toEqual(["shoes"]);
  });

  it("fills categories missing from an older record with defaults", () => {
    const loaded = parseLook({ version: 1, look: { hair: "puff-coral" } });
    expect(loaded?.look).toEqual(lookWith({ hair: "puff-coral" }));
  });

  it("keeps categories from a newer version when it saves again", () => {
    const loaded = parseLook({
      version: 1,
      look: { ...DEFAULT_LOOK, wings: "wings-gold", tint: { hair: "#ff0000" } },
    });
    expect(loaded?.extra).toEqual({ wings: "wings-gold", tint: { hair: "#ff0000" } });

    saveLook(lookWith({ hair: "puff-coral" }), loaded?.extra, localStorage);
    const raw = JSON.parse(localStorage.getItem(LOOK_STORAGE_KEY) ?? "{}");
    expect(raw.look.wings).toBe("wings-gold");
    expect(raw.look.tint).toEqual({ hair: "#ff0000" });
    expect(raw.look.hair).toBe("puff-coral");
  });

  it("rejects values that are not a look record", () => {
    for (const raw of [null, 3, "look", [], {}, { version: "1", look: {} }, { version: 1 }]) {
      expect(parseLook(raw)).toBeNull();
    }
  });

  it("backs up a damaged record instead of deleting it", () => {
    localStorage.setItem(LOOK_STORAGE_KEY, "{not json");
    expect(loadLook(localStorage).look).toEqual(DEFAULT_LOOK);
    expect(backups()).toEqual(["{not json"]);
    // The damaged record stays until the user changes the look.
    expect(localStorage.getItem(LOOK_STORAGE_KEY)).toBe("{not json");
  });

  it("backs up a record from a newer schema version before it is overwritten", () => {
    const newer = JSON.stringify({ version: 2, look: { hair: "puff-coral" } });
    localStorage.setItem(LOOK_STORAGE_KEY, newer);
    const loaded = loadLook(localStorage);
    expect(loaded.look.hair).toBe("puff-coral");
    expect(loaded.writable).toBe(true);
    expect(backups()).toEqual([newer]);
  });

  it("keeps every backup when unreadable records are found more than once", () => {
    localStorage.setItem(LOOK_STORAGE_KEY, "first");
    loadLook(localStorage);
    localStorage.setItem(LOOK_STORAGE_KEY, "second");
    loadLook(localStorage);
    expect(backups().sort()).toEqual(["first", "second"]);
  });

  it("marks the look read-only when an unreadable record cannot be backed up", () => {
    localStorage.setItem(LOOK_STORAGE_KEY, "{not json");
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("QuotaExceededError");
    });
    const loaded = loadLook(localStorage);
    vi.restoreAllMocks();
    expect(loaded.writable).toBe(false);
    expect(localStorage.getItem(LOOK_STORAGE_KEY)).toBe("{not json");
  });

  it("works without storage", () => {
    expect(loadLook(null).look).toEqual(DEFAULT_LOOK);
    expect(saveLook(DEFAULT_LOOK, {}, null)).toBe(false);
  });
});
