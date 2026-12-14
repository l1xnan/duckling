import { describe, expect, it } from 'vitest';

import {
  insertIndexFromCenters,
  rectContains,
} from '@/lib/crossWindowHit';

describe('cross-window hit geometry', () => {
  const centers = [
    { index: 0, center: 10 },
    { index: 1, center: 30 },
    { index: 2, center: 50 },
  ];

  it('inserts before the first tab whose center is to the right of the pointer', () => {
    expect(insertIndexFromCenters(centers, 5, 3)).toBe(0);
    expect(insertIndexFromCenters(centers, 20, 3)).toBe(1);
    expect(insertIndexFromCenters(centers, 40, 3)).toBe(2);
    expect(insertIndexFromCenters(centers, 50, 3)).toBeUndefined();
    expect(insertIndexFromCenters(centers, 80, 3)).toBeUndefined();
  });

  it('appends when there are no tab centers', () => {
    expect(insertIndexFromCenters([], 10, 2)).toBeUndefined();
  });

  it('treats the right and bottom edges as outside, with optional slop', () => {
    const rect = { x: 10, y: 20, width: 100, height: 40 };
    expect(rectContains(rect, 10, 20)).toBe(true);
    expect(rectContains(rect, 109, 59)).toBe(true);
    expect(rectContains(rect, 110, 20)).toBe(false);
    expect(rectContains(rect, 10, 60)).toBe(false);
    expect(rectContains(rect, 112, 20, 6)).toBe(true);
    expect(rectContains(rect, 4, 20, 6)).toBe(true);
    expect(rectContains(rect, 3, 20, 6)).toBe(false);
  });
});