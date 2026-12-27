import { describe, expect, it } from 'vitest';
import { barPlace, between, hex, inside, moved, resized, straight } from './draw';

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
  it('keeps the toolbar visible', () => {
    const bar = { width: 40, height: 10 };
    expect(barPlace(area, bar, all)).toEqual({ x: 8, y: 38 });
    expect(barPlace({ x: 50, y: 30, width: 50, height: 50 }, bar, all)).toEqual({ x: 52, y: 12 });
    expect(barPlace({ x: 0, y: 0, ...all }, bar, all)).toEqual({ x: 52, y: 62 });
  });
  it('writes colours', () => expect(hex(255, 0, 10)).toBe('#FF000A'));
});
