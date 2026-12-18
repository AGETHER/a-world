import { describe, expect, it } from "vitest";

import {
  SWATCH_BACKGROUND,
  SWATCH_EDGE,
  contrastRatio,
  isHexColour,
  normaliseHex,
  relativeLuminance,
  swatchEdge,
} from "../lib/colour";
import { OPTIONS, PALETTE } from "../lib/workshop";

describe("hex colours", () => {
  it("accepts #rgb and #rrggbb in any case and normalises to lowercase #rrggbb", () => {
    expect(normaliseHex("#E07A5F")).toBe("#e07a5f");
    expect(normaliseHex("#e75")).toBe("#ee7755");
    expect(normaliseHex("#FFF")).toBe("#ffffff");
  });

  it("rejects anything else", () => {
    for (const value of [
      "",
      "#",
      "#12",
      "#1234",
      "#12345",
      "#1234567",
      "#12345678",
      "#gggggg",
      "e07a5f",
      "red",
      "rgb(1,2,3)",
      " #ff8800",
      "#ff8800 ",
    ]) {
      expect(isHexColour(value), value).toBe(false);
    }
  });
});

describe("contrast", () => {
  it("matches the WCAG reference values", () => {
    expect(relativeLuminance("#000000")).toBe(0);
    expect(relativeLuminance("#ffffff")).toBeCloseTo(1, 5);
    expect(contrastRatio("#000000", "#ffffff")).toBeCloseTo(21, 5);
    expect(contrastRatio("#ffffff", "#000000")).toBeCloseTo(21, 5);
    expect(contrastRatio("#7cb9e8", "#7cb9e8")).toBe(1);
  });

  it("keeps every palette and option swatch visible on its button", () => {
    const colours = [
      ...PALETTE.map((p) => p.hex),
      ...Object.values(OPTIONS).flatMap((list) => list.map((o) => o.color)),
    ];
    for (const hex of colours) {
      const edge = swatchEdge(hex);
      expect(contrastRatio(edge, SWATCH_BACKGROUND), hex).toBeGreaterThanOrEqual(3);
      // A swatch too light for its button always gets the dark edge.
      if (contrastRatio(hex, SWATCH_BACKGROUND) < 3) expect(edge, hex).toBe(SWATCH_EDGE);
      else expect(edge, hex).toBe(hex);
    }
  });

  it("draws a dark edge only around light swatches", () => {
    expect(swatchEdge("#2f2a28")).toBe("#2f2a28");
    expect(swatchEdge("#fdfbf6")).not.toBe("#fdfbf6");
  });
});
