import type { TreemapNodeView } from "../types";

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface LayoutBox {
  node: TreemapNodeView;
  rect: Rect;
  depth: number;
  colorIndex: number;
  headerHeight: number;
  isContainer: boolean;
  isUmbrella: boolean;
}

const PALETTE_COUNT = 8;

/**
 * Deterministic 32-bit FNV-1a hash so folder branch colors stay stable
 * across refreshes and drill-downs.
 */
export function hashName(name: string): number {
  let hash = 2166136261;
  for (let i = 0; i < name.length; i += 1) {
    hash ^= name.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return hash >>> 0;
}

interface WeightedItem {
  node: TreemapNodeView;
  area: number;
}

/**
 * Bruls-Huizing-van Wijk Squarified Treemap layout for one level.
 */
function squarifyLevel(items: TreemapNodeView[], bounds: Rect): Array<{ node: TreemapNodeView; rect: Rect }> {
  const valid = items.filter((n) => n.allocated_bytes > 0);
  if (valid.length === 0 || bounds.w <= 1 || bounds.h <= 1) {
    return [];
  }

  const totalValue = valid.reduce((acc, item) => acc + item.allocated_bytes, 0);
  const totalArea = bounds.w * bounds.h;
  if (totalValue <= 0 || totalArea <= 0) return [];

  const sorted: WeightedItem[] = [...valid]
    .sort((a, b) => b.allocated_bytes - a.allocated_bytes)
    .map((node) => ({
      node,
      area: (node.allocated_bytes / totalValue) * totalArea,
    }));

  const results: Array<{ node: TreemapNodeView; rect: Rect }> = [];
  let rem = { ...bounds };
  let idx = 0;

  while (idx < sorted.length && rem.w > 0.5 && rem.h > 0.5) {
    const shortSide = Math.min(rem.w, rem.h);
    const row: WeightedItem[] = [sorted[idx]];
    let rowSum = sorted[idx].area;
    let bestWorst = worstAspect(row, rowSum, shortSide);
    idx += 1;

    while (idx < sorted.length) {
      const next = sorted[idx];
      const nextSum = rowSum + next.area;
      row.push(next);
      const nextWorst = worstAspect(row, nextSum, shortSide);
      if (nextWorst <= bestWorst) {
        rowSum = nextSum;
        bestWorst = nextWorst;
        idx += 1;
      } else {
        row.pop();
        break;
      }
    }

    // Place `row` along the short side of `rem`.
    if (rem.w >= rem.h) {
      const stripW = rowSum / rem.h;
      let y = rem.y;
      for (const item of row) {
        const h = stripW > 0 ? item.area / stripW : 0;
        results.push({
          node: item.node,
          rect: { x: rem.x, y, w: stripW, h },
        });
        y += h;
      }
      rem = { x: rem.x + stripW, y: rem.y, w: Math.max(0, rem.w - stripW), h: rem.h };
    } else {
      const stripH = rowSum / rem.w;
      let x = rem.x;
      for (const item of row) {
        const w = stripH > 0 ? item.area / stripH : 0;
        results.push({
          node: item.node,
          rect: { x, y: rem.y, w, h: stripH },
        });
        x += w;
      }
      rem = { x: rem.x, y: rem.y + stripH, w: rem.w, h: Math.max(0, rem.h - stripH) };
    }
  }

  return results;
}

function worstAspect(row: WeightedItem[], sum: number, side: number): number {
  if (row.length === 0 || sum <= 0 || side <= 0) return Number.POSITIVE_INFINITY;
  let maxA = 0;
  let minA = Number.POSITIVE_INFINITY;
  for (const item of row) {
    if (item.area > maxA) maxA = item.area;
    if (item.area < minA) minA = item.area;
  }
  const s2 = side * side;
  const sum2 = sum * sum;
  return Math.max((s2 * maxA) / sum2, sum2 / (s2 * Math.max(minA, 1e-6)));
}

function canExpandContainer(rect: Rect, depth: number, isAuto: boolean): boolean {
  if (!isAuto) {
    return rect.w >= 76 && rect.h >= 54;
  }
  if (depth === 1) return rect.w >= 96 && rect.h >= 68;
  if (depth === 2) return rect.w >= 106 && rect.h >= 72;
  if (depth === 3) return rect.w >= 118 && rect.h >= 78;
  return rect.w >= 128 && rect.h >= 84;
}

/**
 * Recursively lay out nested treemap boxes.
 * When `maxDepth === 0`, runs in Auto area-adaptive mode up to 6 levels deep.
 * Otherwise uses fixed depth `1..4`.
 */
export function buildNestedTreemapLayout(
  root: TreemapNodeView,
  bounds: Rect,
  maxDepth: number,
): LayoutBox[] {
  const boxes: LayoutBox[] = [];
  const gap = 3;
  const isAuto = maxDepth === 0;
  const effectiveMaxDepth = isAuto ? 6 : maxDepth;
  const totalCanvasArea = bounds.w * bounds.h;

  function recurse(
    children: TreemapNodeView[],
    area: Rect,
    depth: number,
    parentColorIndex: number | null,
  ) {
    if (depth > effectiveMaxDepth || children.length === 0 || area.w < 12 || area.h < 12) {
      return;
    }

    const placed = squarifyLevel(children, area);
    let prevSiblingColor: number | null = null;

    placed.forEach((entry) => {
      const inset = depth === 1 ? gap / 2 : depth <= 2 ? 1.5 : 1;
      const rect: Rect = {
        x: entry.rect.x + inset,
        y: entry.rect.y + inset,
        w: Math.max(0, entry.rect.w - inset * 2),
        h: Math.max(0, entry.rect.h - inset * 2),
      };
      if (rect.w < 2 || rect.h < 2) return;

      const hasNestedChildren =
        depth < effectiveMaxDepth &&
        entry.node.kind === "directory" &&
        entry.node.children.length > 0 &&
        canExpandContainer(rect, depth, isAuto);

      const isUmbrella =
        depth === 1 &&
        hasNestedChildren &&
        totalCanvasArea > 0 &&
        rect.w * rect.h >= totalCanvasArea * 0.35 &&
        entry.node.children.length >= 2;

      let colorIndex: number;
      if (parentColorIndex !== null) {
        colorIndex = parentColorIndex;
      } else {
        let nextColor = hashName(entry.node.name) % PALETTE_COUNT;
        if (!isUmbrella && prevSiblingColor !== null && nextColor === prevSiblingColor) {
          nextColor = (nextColor + 1) % PALETTE_COUNT;
        }
        colorIndex = nextColor;
        prevSiblingColor = isUmbrella ? null : nextColor;
      }

      const headerHeight = hasNestedChildren
        ? depth === 1
          ? 25
          : depth === 2
            ? 22
            : 20
        : 0;

      boxes.push({
        node: entry.node,
        rect,
        depth,
        colorIndex,
        headerHeight,
        isContainer: hasNestedChildren,
        isUmbrella,
      });

      if (hasNestedChildren) {
        const innerPad = depth <= 2 ? 4 : 3;
        const inner: Rect = {
          x: rect.x + innerPad,
          y: rect.y + headerHeight,
          w: Math.max(0, rect.w - innerPad * 2),
          h: Math.max(0, rect.h - headerHeight - innerPad),
        };
        if (inner.w >= 20 && inner.h >= 18) {
          recurse(entry.node.children, inner, depth + 1, isUmbrella ? null : colorIndex);
        }
      }
    });
  }

  recurse(root.children, bounds, 1, null);
  return boxes;
}

/**
 * Find the deepest (most specific) box under pointer coordinates `(x, y)`.
 */
export function hitTestLayout(boxes: LayoutBox[], x: number, y: number): LayoutBox | null {
  let hit: LayoutBox | null = null;
  for (let i = boxes.length - 1; i >= 0; i -= 1) {
    const b = boxes[i];
    if (
      x >= b.rect.x &&
      x <= b.rect.x + b.rect.w &&
      y >= b.rect.y &&
      y <= b.rect.y + b.rect.h
    ) {
      if (!hit || b.depth > hit.depth) {
        hit = b;
      }
    }
  }
  return hit;
}
