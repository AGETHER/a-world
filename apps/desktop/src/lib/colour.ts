// Character Workshop (CHW-4): hex colour validation and WCAG contrast helpers.
// Pure functions, no dependency: the reducer validates with them, the panel uses them for
// readable swatches.

/** `#rgb` or `#rrggbb` (any case) to lowercase `#rrggbb`; anything else gives `null`. */
export function normaliseHex(value: string): string | null {
  const match = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(value);
  if (!match?.[1]) return null;
  const digits = match[1].toLowerCase();
  if (digits.length === 6) return `#${digits}`;
  return `#${[...digits].map((d) => d + d).join("")}`;
}

export function isHexColour(value: string): boolean {
  return normaliseHex(value) !== null;
}

function channel(byte: number): number {
  const c = byte / 255;
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

/** WCAG 2.x relative luminance of a valid hex colour (0 = black, 1 = white). */
export function relativeLuminance(hex: string): number {
  const n = normaliseHex(hex);
  if (!n) throw new Error(`not a hex colour: ${hex}`);
  const value = Number.parseInt(n.slice(1), 16);
  const r = channel((value >> 16) & 0xff);
  const g = channel((value >> 8) & 0xff);
  const b = channel(value & 0xff);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** WCAG contrast ratio between two colours, from 1 (same) to 21 (black on white). */
export function contrastRatio(a: string, b: string): number {
  const [hi, lo] = [relativeLuminance(a), relativeLuminance(b)].sort((x, y) => y - x) as [
    number,
    number,
  ];
  return (hi + 0.05) / (lo + 0.05);
}

/** The background the swatches sit on (the option buttons). */
export const SWATCH_BACKGROUND = "#ffffff";
/** Edge drawn around a swatch that is too light to see on its background. */
export const SWATCH_EDGE = "#6b6158";

/**
 * The edge colour of a swatch: the swatch itself when it already stands out from the white
 * button (WCAG 1.4.11, at least 3:1), otherwise a dark edge so the swatch stays visible.
 */
export function swatchEdge(hex: string): string {
  return contrastRatio(hex, SWATCH_BACKGROUND) >= 3 ? hex : SWATCH_EDGE;
}
