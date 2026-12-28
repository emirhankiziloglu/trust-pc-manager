import { describe, expect, it } from 'vitest';
import { barPlaces, between, hex, inside, moved, resized, straight } from './draw';

const all = { width: 100, height: 80 };
const area = { x: 10, y: 10, width: 20, height: 20 };

describe('screenshot area', () => {
  it('includes both corners, in any direction', () => {
    expect(between({ x: 5, y: 9 }, { x: 2, y: 9 })).toEqual({ x: 2, y: 9, width: 4, height: 1 });
    expect(between({ x: 0, y: 0 }, { x: 99, y: 79 })).toEqual({ x: 0, y: 0, ...all });
    expect(inside({ x: 29, y: 29 }, area) && !inside({ x: 30, y: 29 }, area)).toBe(true);
  });
  it('stays on the screen', () => {
    expect(moved(area, -50, 500, all)).toEqual({ x: 0, y: 60, width: 20, height: 20 });
    expect(resized(area, [1, 1], 500, 500, all)).toEqual({ x: 10, y: 10, width: 90, height: 70 });
  });
  it('turns over when a side is dragged past the other', () => {
    expect(resized(area, [1, 0], -25, 7, all)).toEqual({ x: 5, y: 10, width: 5, height: 20 });
    expect(resized(area, [1, 0], -20, 0, all).width).toBe(1);
    expect(resized({ x: 99, y: 0, width: 1, height: 1 }, [-1, 0], 1, 0, all)).toEqual({ x: 99, y: 0, width: 1, height: 1 });
  });
  it('makes squares and straight lines with Shift', () => {
    expect(straight({ x: 0, y: 0 }, { x: -10, y: 4 }, false)).toEqual({ x: -10, y: 10 });
    expect(straight({ x: 0, y: 0 }, { x: 10, y: 1 }, true)).toEqual({ x: 10, y: 0 });
  });
  it('puts the bars right of and below the area', () => {
    const [page, side, bottom] = [{ width: 1920, height: 1080 }, { width: 44, height: 440 }, { width: 180, height: 44 }];
    const at = (x: number, y: number, width: number, height: number) => barPlaces({ x, y, width, height }, side, bottom, page);
    expect(at(200, 200, 800, 600)).toEqual({ side: { x: 1008, y: 360 }, bottom: { x: 820, y: 808 } });
    // At the right edge the upright bar changes sides, at the lower edge the flat one goes above.
    expect(at(1500, 200, 420, 600).side).toEqual({ x: 1448, y: 360 });
    expect(at(200, 500, 800, 580).bottom).toEqual({ x: 820, y: 448 });
    // The whole screen: both inside, one above the other.
    expect(at(0, 0, 1920, 1080)).toEqual({ side: { x: 1868, y: 580 }, bottom: { x: 1732, y: 1028 } });
  });
  it('keeps the bars on the screen and apart', () => {
    const [side, bottom] = [{ width: 44, height: 440 }, { width: 180, height: 44 }];
    for (const page of [{ width: 1920, height: 1080 }, { width: 1280, height: 720 }, { width: 1024, height: 600 }]) {
      for (let x = 0; x < page.width; x += 61) for (let y = 0; y < page.height; y += 53) {
        for (const w of [1, 40, 300, 900, page.width]) for (const h of [1, 40, 300, page.height]) {
          const area = { x, y, width: Math.min(w, page.width - x), height: Math.min(h, page.height - y) };
          const p = barPlaces(area, side, bottom, page);
          for (const [at, size] of [[p.side, side], [p.bottom, bottom]] as const) {
            expect(at.x >= 0 && at.y >= 0 && at.x + size.width <= page.width && at.y + size.height <= page.height, JSON.stringify({ page, area, p })).toBe(true);
          }
          const apart = p.side.x + side.width <= p.bottom.x || p.side.x >= p.bottom.x + bottom.width || p.side.y + side.height <= p.bottom.y || p.side.y >= p.bottom.y + bottom.height;
          expect(apart, JSON.stringify({ page, area, p })).toBe(true);
        }
      }
    }
  });
  it('writes colours', () => expect(hex(255, 0, 10)).toBe('#FF000A'));
});
