// Line curves and line jumps (story 104): the points a connection is drawn through, from the points
// it is routed through. A port of Archi's RoundedPolylineConnection and PolarPoint
// (sources/archi/com.archimatetool.editor/src/com/archimatetool/editor/diagram/figures), with its
// integer points, so that a view looks as in Archi (web/unit/line-path.test.mjs: Archi's own points).
//
// No DOM (tested in Node).

export type Pt = [number, number];

export interface LineStyle {
  /** Arcs at bendpoints (Archi's USE_LINE_CURVES). */
  curves: boolean;
  /** Half circles where a line crosses another one (Archi's USE_LINE_JUMPS). */
  jumps: boolean;
}

/** How connections are drawn, on the canvas and in exports (Settings ▸ Canvas); Archi's defaults. */
export const lineStyle: LineStyle = { curves: true, jumps: true };

const CURVE_MAX_RADIUS = 14;
const JUMP_RADIUS = 5;
/** Intermediate points of an arc or half circle. */
const STEPS = 6;
const PI2 = Math.PI * 2;

const distance = (a: Pt, b: Pt) => Math.hypot(b[0] - a[0], b[1] - a[1]);

/** PolarPoint.theta of `p` seen from `pole`: counter-clockwise on the screen, 0 = right (NaN when they are equal). */
function theta(pole: Pt, p: Pt): number {
  const angle = Math.acos((p[0] - pole[0]) / distance(pole, p));
  return p[1] > pole[1] ? PI2 - angle : angle;
}

/** PolarPoint.toAbsolutePoint. Java rounds NaN to 0. */
function at(pole: Pt, r: number, angle: number): Pt {
  return [pole[0] + (Math.round(r * Math.cos(angle)) || 0), pole[1] + (Math.round(-r * Math.sin(angle)) || 0)];
}

const same = (a: Pt, b: Pt) => a[0] === b[0] && a[1] === b[1];
const between = (v: number, a: number, b: number) => v >= Math.min(a, b) && v <= Math.max(a, b);

/** Where two segments cross, cut to integers; null at their ends or without a crossing. */
function lineIntersect(p1: Pt, p2: Pt, p3: Pt, p4: Pt): Pt | null {
  const denom = (p4[1] - p3[1]) * (p2[0] - p1[0]) - (p4[0] - p3[0]) * (p2[1] - p1[1]);
  if (denom === 0) return null; // parallel
  const ua = ((p4[0] - p3[0]) * (p1[1] - p3[1]) - (p4[1] - p3[1]) * (p1[0] - p3[0])) / denom;
  const ub = ((p2[0] - p1[0]) * (p1[1] - p3[1]) - (p2[1] - p1[1]) * (p1[0] - p3[0])) / denom;
  if (!(ua >= 0 && ua <= 1 && ub >= 0 && ub <= 1)) return null;
  const c: Pt = [Math.trunc(p1[0] + ua * (p2[0] - p1[0])), Math.trunc(p1[1] + ua * (p2[1] - p1[1]))];
  const inside = between(c[0], p1[0], p2[0]) && between(c[1], p1[1], p2[1]) && between(c[0], p3[0], p4[0]) && between(c[1], p3[1], p4[1]);
  return inside && ![p1, p2, p3, p4].some((p) => same(c, p)) ? c : null;
}

/** Adds the segment from `start` to `end`, with a half circle at each crossing with `others`. */
function addSegment(start: Pt, end: Pt, others: Pt[][], out: Pt[]) {
  out.push(start);
  const direction = theta(start, end);
  const angle = direction % Math.PI;
  const reverse = direction !== angle;
  const crossings: Pt[] = [];
  for (const line of others) {
    for (let j = 0; j < line.length - 1; j++) {
      const [a, b] = [line[j], line[j + 1]];
      const c = lineIntersect(start, end, a, b);
      // Not too close to an end; of the two lines the one with the larger angle jumps.
      if (c && [start, end, a, b].every((p) => distance(c, p) > JUMP_RADIUS) && angle > theta(a, b) % Math.PI && !crossings.some((p) => same(p, c)))
        crossings.push(c);
    }
  }
  if (crossings.length) {
    // From start to end, along the axis on which two points are further apart.
    const sorted = [start, ...crossings].sort((p, q) => {
      const [dx, dy] = [p[0] - q[0], p[1] - q[1]];
      return Math.abs(dx) > Math.abs(dy) ? dx : dy;
    });
    if (sorted[0] !== start) sorted.reverse();
    for (const c of sorted.slice(1))
      for (let a = 0; a <= STEPS; a++) out.push(at(c, JUMP_RADIUS, reverse ? angle - (a * Math.PI) / STEPS : angle - Math.PI + (a * Math.PI) / STEPS));
  }
  out.push(end);
}

/** The points Archi draws a connection through; `others` = the routed points of the lines it may cross. */
export function drawnPoints(points: Pt[], others: Pt[][], style: LineStyle): Pt[] {
  if (points.length < 2) return points;
  const crossed = style.jumps ? others : [];
  const out: Pt[] = [];
  let prev = points[0];
  for (let i = 1; i < points.length; i++) {
    const bend = points[i];
    if (i === points.length - 1 || !style.curves) {
      addSegment(prev, bend, crossed, out);
      prev = bend;
      continue;
    }
    const next = points[i + 1];
    const [from, to] = [theta(bend, prev), theta(bend, next)];
    let arc = (to - from + PI2) % PI2;
    const forward = arc < Math.PI;
    if (!forward) arc = PI2 - arc;
    const radius = Math.min(CURVE_MAX_RADIUS, distance(bend, prev) / 2, distance(bend, next) / 2);
    const middle = (forward ? from : to) + arc / 2;
    const centre = at(bend, radius, middle);
    const arcRadius = radius * Math.sin(arc / 2);
    const first = (Math.PI + arc) / 2 + middle;
    const full = Math.PI - arc;
    // From the previous segment (0) to the next one (1).
    const onArc = (part: number) => at(centre, arcRadius, first + full * (forward ? 1 - part : part));
    addSegment(prev, onArc(0), crossed, out);
    for (let a = 1; a < STEPS; a++) out.push(onArc(a / STEPS));
    prev = onArc(1);
  }
  return out;
}

/** `drawnPoints` for every connection of a view. Only lines whose boxes overlap are compared. */
export function drawnLines(lines: Pt[][], style: LineStyle): Pt[][] {
  const near: number[][] = lines.map(() => []);
  if (style.jumps) {
    const boxes = lines.map((pts, i) => {
      const box = { i, x1: Infinity, y1: Infinity, x2: -Infinity, y2: -Infinity };
      for (const [x, y] of pts) {
        box.x1 = Math.min(box.x1, x);
        box.y1 = Math.min(box.y1, y);
        box.x2 = Math.max(box.x2, x);
        box.y2 = Math.max(box.y2, y);
      }
      return box;
    });
    boxes.sort((a, b) => a.x1 - b.x1);
    boxes.forEach((a, k) => {
      for (let n = k + 1; n < boxes.length && boxes[n].x1 <= a.x2; n++) {
        const b = boxes[n];
        if (b.y1 > a.y2 || b.y2 < a.y1) continue;
        near[a.i].push(b.i);
        near[b.i].push(a.i);
      }
    });
  }
  return lines.map((pts, i) =>
    drawnPoints(
      pts,
      near[i].sort((a, b) => a - b).map((n) => lines[n]),
      style,
    ),
  );
}
