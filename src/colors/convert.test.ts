import { describe, expect, it } from 'vitest';
import { fromHsv, parseHex, shades, toHex, toHsv } from './convert';

describe('colours', () => {
  it('reads what people type', () => {
    expect(parseHex('#fa0')).toEqual([255, 170, 0]);
    expect(parseHex(' 0B57c9 ')).toEqual([11, 87, 201]);
    for (const bad of ['', '#12', '12345', 'ggg', '#1234567']) expect(parseHex(bad)).toBeNull();
    expect(toHex([11, 87, 201])).toBe('#0b57c9');
  });
  it('comes back from HSV unchanged', () => {
    for (let i = 0; i < 0x1000000; i += 4099) {
      const rgb = [i >> 16, (i >> 8) & 255, i & 255] as [number, number, number];
      expect(fromHsv(toHsv(rgb))).toEqual(rgb);
    }
    expect(toHsv([255, 128, 0]).map((v) => Math.round(v * 100) / 100)).toEqual([30.12, 1, 1]);
    expect(fromHsv([360, 1, 1])).toEqual([255, 0, 0]);
  });
  it('makes shades from light to dark', () => {
    expect(shades([128, 0, 0])).toEqual([[205, 0, 0], [166, 0, 0], [77, 0, 0], [52, 0, 0]]);
    expect(shades([255, 0, 0])[0]).toEqual([255, 34, 0]);
    expect(shades([0, 0, 0])[3]).toEqual([0, 0, 0]);
  });
});
