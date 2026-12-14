export type TabCenter = {
  index: number;
  center: number;
};

/**
 * Insert-before index from a pointer x and each tab's horizontal center.
 * Past every center means append (undefined).
 */
export function insertIndexFromCenters(
  centers: TabCenter[],
  x: number,
  length: number,
): number | undefined {
  const sorted = [...centers].sort((a, b) => a.center - b.center);
  for (const tab of sorted) {
    if (x < tab.center) {
      const index = Math.max(0, Math.min(tab.index, length));
      return index >= length ? undefined : index;
    }
  }
  return undefined;
}

export type ScreenRect = {
  x: number;
  y: number;
  width: number;
  height: number;
};

export function rectContains(
  rect: ScreenRect,
  x: number,
  y: number,
  slop = 0,
): boolean {
  return (
    x >= rect.x - slop &&
    y >= rect.y - slop &&
    x < rect.x + rect.width + slop &&
    y < rect.y + rect.height + slop
  );
}
