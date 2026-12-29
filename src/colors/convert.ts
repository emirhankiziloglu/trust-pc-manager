/** 0 to 255 each. */
export type Rgb = [number, number, number];
/** Hue in degrees, saturation and value from 0 to 1. */
export type Hsv = [number, number, number];

export const toHex = (rgb: Rgb) => `#${rgb.map((v) => v.toString(16).padStart(2, '0')).join('')}`;

/** Takes 3 or 6 digits, with or without #. */
export function parseHex(text: string): Rgb | null {
  const digits = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(text.trim())?.[1];
  if (!digits) return null;
  const long = digits.length === 3 ? [...digits].map((d) => d + d).join('') : digits;
  return [0, 2, 4].map((i) => parseInt(long.slice(i, i + 2), 16)) as Rgb;
}

export function toHsv([red, green, blue]: Rgb): Hsv {
  const [r, g, b] = [red / 255, green / 255, blue / 255];
  const max = Math.max(r, g, b);
  const d = max - Math.min(r, g, b);
  const sixth = !d ? 0 : max === r ? (g - b) / d : max === g ? 2 + (b - r) / d : 4 + (r - g) / d;
  return [((sixth * 60) + 360) % 360, max ? d / max : 0, max];
}

export function fromHsv([h, s, v]: Hsv): Rgb {
  const part = (n: number) => {
    const k = (n + h / 60) % 6;
    return Math.round((v - v * s * Math.max(0, Math.min(k, 4 - k, 1))) * 255);
  };
  return [part(5), part(3), part(1)];
}

/** Two lighter and two darker shades, from light to dark. Very light and very dark ones also turn a little. */
export function shades(rgb: Rgb): [Rgb, Rgb, Rgb, Rgb] {
  const [h, s, v] = toHsv(rgb);
  const up = 1 - v < 0.15 ? 1 : 0;
  const down = v < 0.3 ? 1 : 0;
  const lighter = (turn: number, by: number) => fromHsv([Math.min(h + turn * up, 360), s, Math.min(v + by, 1)]);
  const darker = (turn: number, by: number) => fromHsv([Math.max(h - turn * down, 0), s, Math.max(v - by, 0)]);
  return [lighter(8, 0.3), lighter(4, 0.15), darker(4, 0.2), darker(8, 0.3)];
}
