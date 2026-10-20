// Element figures for Strategy, Motivation, Implementation & Migration, Grouping and Location,
// translated from Archi's FIG/elements/*Figure.java (see ./types.ts).
//
// Coordinates: Archi draws with integer pixel coordinates and SWT/GDI+ shifts odd-width strokes by
// half a pixel, so an Archi point (x, y) maps to SVG (x + 0.5, y + 0.5) (`o`); even widths map 1:1.
// `lr` is `applyLineWidthOffset` (bounds shrunk by 1); `fp` is `getFigurePositionFromTextPosition`
// for the default CENTER/TOP text, which is all a Figure knows about.

import { fmt, octagon, rect, rounded } from "./shapes";
import type { Box, Colors, Figure } from "./types";
import { shared } from "./business";

const { PI, cos, sin, sqrt, min, max, trunc } = Math;
const idiv = (a: number, b: number) => trunc(a / b);
/** Java `Math.round(float)`. */
const jround = (n: number) => Math.floor(n + 0.5);

/** Archi pixel coordinate → SVG coordinate for a stroke of width `lw`. */
const o = (n: number, lw = 1) => fmt(trunc(lw) % 2 === 1 ? n + 0.5 : n);
const pt = (x: number, y: number, lw = 1) => `${o(x, lw)},${o(y, lw)}`;

/** Polyline / polygon path data from flat coordinates. */
function poly(c: number[], close = true, lw = 1): string {
  let d = "";
  for (let i = 0; i < c.length; i += 2) d += `${i ? " L" : "M"}${pt(c[i], c[i + 1], lw)}`;
  return close ? d + " Z" : d;
}

/** Point on an ellipse at angle `a` (degrees, counter-clockwise, GDI+ polar angle). */
function onEllipse(cx: number, cy: number, rx: number, ry: number, a: number): [number, number] {
  const t = (a * PI) / 180;
  const r = rx === ry ? rx : (rx * ry) / sqrt((ry * cos(t)) ** 2 + (rx * sin(t)) ** 2);
  return [cx + r * cos(t), cy - r * sin(t)];
}

/** SWT `Path.addArc(x, y, w, h, start, sweep)`; `join` connects it to the current point with a line. */
function arc(x: number, y: number, w: number, h: number, start: number, sweep: number, join = false, lw = 1): string {
  const rx = w / 2,
    ry = h / 2,
    cx = x + rx,
    cy = y + ry;
  if (Math.abs(sweep) >= 360) return arc(x, y, w, h, start, 180, join, lw) + arc(x, y, w, h, start + 180, 180, true, lw);
  const [sx, sy] = onEllipse(cx, cy, rx, ry, start);
  const [ex, ey] = onEllipse(cx, cy, rx, ry, start + sweep);
  const flags = `0 ${Math.abs(sweep) > 180 ? 1 : 0} ${sweep > 0 ? 0 : 1}`;
  return `${join ? " L" : "M"}${pt(sx, sy, lw)} A${fmt(rx)},${fmt(ry)} ${flags} ${pt(ex, ey, lw)}`;
}

/** Filled + outlined path in the element colours. */
const shape = (d: string, c: Colors, extra = "") => `<path d="${d}" fill="${c.fill}" stroke="${c.line}" stroke-width="1"${extra}/>`;
/** Stroked path (SWT defaults: flat caps, miter joins). */
const line = (d: string, color: string, lw = 1, extra = "") => `<path d="${d}" fill="none" stroke="${color}" stroke-width="${fmt(lw)}"${extra}/>`;
const solid = (d: string, color: string) => `<path d="${d}" fill="${color}" stroke="none"/>`;
/** `drawOval` / `drawRectangle` / `drawRoundRectangle`. */
const oval = (x: number, y: number, w: number, h: number) => arc(x, y, w, h, 0, 360) + " Z";
const box = (x: number, y: number, w: number, h: number, arcW = 0) =>
  `<rect x="${o(x)}" y="${o(y)}" width="${fmt(w)}" height="${fmt(h)}"${arcW ? ` rx="${fmt(arcW / 2)}"` : ""}`;

/** `applyLineWidthOffset` for line width 1. */
const lr = (b: Box): Box => ({ x: b.x, y: b.y, width: b.width - 1, height: b.height - 1 });
/** `Rectangle.shrink(1, 1)`. */
const shrink = (b: Box): Box => ({ x: b.x + 1, y: b.y + 1, width: b.width - 2, height: b.height - 2 });
/** `getFigurePositionFromTextPosition(rect, ratio)` for CENTER alignment, TOP position. */
function fp(b: Box, ratio = 1): Box {
  const r = { ...b };
  if (b.height * ratio <= b.width) {
    r.width = trunc(b.height * ratio);
    r.x += idiv(b.width - r.width, 2);
  } else {
    r.height = trunc(b.width / ratio);
    r.y += b.height - r.height;
  }
  return r;
}
/** Draw2d `Rectangle.getCenter()`. */
const centre = (r: Box): [number, number] => [r.x + idiv(r.width, 2), r.y + idiv(r.height, 2)];
const right = (b: Box) => b.x + b.width;

/** `getCircleIntersection` (Assessment, CourseOfAction): line (x1,y1)→(x2,y2) with a circle. */
function intersect(x1: number, y1: number, x2: number, y2: number, xc: number, yc: number, r: number): [number, number] | null {
  const bx = x2 - x1,
    by = y2 - y1,
    cx = xc - x1,
    cy = yc - y1;
  const a = bx * bx + by * by;
  const p = (bx * cx + by * cy) / a;
  const disc = p * p - (cx * cx + cy * cy - r * r) / a;
  if (disc < 0) return null;
  const s = -p + sqrt(disc);
  return [x1 - bx * s, y1 - by * s];
}

/** Goal / Outcome / CourseOfAction / Driver target glyph: circles in one path, line width 1.2. */
const target = (x: number, y: number, rings: [number, number][]) => arc(x, y, 13, 13, 0, 360) + rings.map(([d, s]) => arc(x + d, y + d, s, s, 0, 360)).join("");

/** Type 1 `getTextControlMarginHeight() == 0`: the text gets the 4-px top/bottom margins back. */
const noMargin = (b: Box): Box => ({ ...b, y: b.y - 4, height: b.height + 8 });

// Type 0 bodies.
const RECT = (b: Box, c: Colors) => rect(b, c);
const ROUND = (b: Box, c: Colors) => rounded(b, c);
const OCT = (b: Box, c: Colors) => octagon(b, c);

/** DeliverableFigure#getFigurePath. */
function deliverablePath(curve: number, r: Box, inset: number): string {
  const bottom = r.y + r.height,
    rgt = r.x + r.width,
    cy = bottom - curve;
  return `M${pt(r.x + inset, r.y + inset)} L${pt(r.x + inset, cy - 1)} Q${pt(r.x + idiv(r.width, 4), bottom + curve - inset)} ${pt(r.x + idiv(r.width, 2) + 1, cy)} Q${pt(rgt - idiv(r.width, 4), cy - curve - 1)} ${pt(rgt - inset, cy)} L${pt(rgt - inset, r.y + inset)} Z`;
}

/** ParallelogramFigureDelegate (Requirement, Constraint). */
function parallelogram(b: Box, c: Colors, slash: boolean): string {
  const r = lr(b),
    F = 16;
  let svg = shape(poly([r.x + F, r.y, r.x + r.width, r.y, r.x + r.width - F, r.y + r.height, r.x, r.y + r.height]), c);
  if (slash) svg += line(poly([r.x + F + 20, r.y, r.x + 20, r.y + r.height], false), c.line);
  return svg;
}

export const other: Record<string, Figure> = {
  // ResourceFigure
  Resource: {
    body0: RECT,
    iconOffset: 22,
    icon: (b, c) => {
      const x = right(b) - 20,
        y = b.y + 7;
      return (
        `${box(x, y, 15, 10, 3)} fill="none" stroke="${c.icon}"/>${box(x + 15, y + 3, 2, 4, 1)} fill="none" stroke="${c.icon}"/>` +
        line([3, 6, 9].map((dx) => poly([x + dx, y + 2, x + dx, y + 8], false)).join(" "), c.icon)
      );
    },
    body1: (b, c) => {
      const r = lr(b),
        nw = idiv(r.width, 12),
        nh = idiv(r.height, 3);
      const { x, y } = r,
        R = x + r.width,
        B = y + r.height,
        a1 = 5,
        a2 = 3;
      const ny = y + idiv(r.height - nh, 2),
        nx = R - nw;
      const d = `M${pt(x + a1, y)} L${pt(nx - a1, y)} C${pt(nx - a1, y)} ${pt(nx, y)} ${pt(nx, y + a1)} L${pt(nx, ny)} L${pt(R - a1, ny)} C${pt(R - a2, ny)} ${pt(R, ny)} ${pt(R, ny + a2)} L${pt(R, ny + nh - a1)} C${pt(R, ny + nh - a2)} ${pt(R, ny + nh)} ${pt(R - a2, ny + nh)} L${pt(nx, ny + nh)} L${pt(nx, B - a1)} C${pt(nx, B - a1)} ${pt(nx, B)} ${pt(nx - a1, B)} L${pt(x + a1, B)} C${pt(x + a1, B)} ${pt(x, B)} ${pt(x, B - a1)} L${pt(x, y + a1)} C${pt(x, y + a1)} ${pt(x, y)} ${pt(x + a1, y)} Z`;
      const top = y + idiv(r.height, 5),
        bot = y + idiv(r.height * 4, 5),
        gap = idiv(r.width, 6);
      const lines = [nx, ny, nx, ny + nh, ...[1, 2, 3].flatMap((i) => [x + gap * i, top, x + gap * i, bot])];
      let ld = "";
      for (let i = 0; i < lines.length; i += 4) ld += poly(lines.slice(i, i + 4), false) + " ";
      return shape(d, c) + line(ld, c.line);
    },
  },

  // CapabilityFigure
  Capability: {
    text1: noMargin,
    body0: ROUND,
    iconOffset: 19,
    icon: (b, c) => {
      const x = right(b) - 17,
        y = b.y + 5;
      const cells = [
        [8, 0],
        [4, 4],
        [8, 4],
        [0, 8],
        [4, 8],
        [8, 8],
      ];
      return cells.map(([dx, dy]) => `${box(x + dx, y + dy, 4, 4)} fill="none" stroke="${c.icon}"/>`).join("");
    },
    body1: (b, c) => {
      const r = lr(fp(b));
      const bl = min(r.height / 3, r.width / 3);
      const x = r.x + (r.width - 3 * bl) / 2,
        y = r.y + (r.height - 3 * bl) / 2;
      const P = (i: number, j: number) => [x + i * bl, y + j * bl];
      const outline = poly([...P(0, 3), ...P(0, 2), ...P(1, 2), ...P(1, 1), ...P(2, 1), ...P(2, 0), ...P(3, 0), ...P(3, 3)]);
      const inner = [
        [1, 3, 1, 2],
        [2, 3, 2, 1],
        [1, 2, 3, 2],
        [2, 1, 3, 1],
      ]
        .map(([i1, j1, i2, j2]) => poly([...P(i1, j1), ...P(i2, j2)], false))
        .join(" ");
      return shape(outline, c) + line(inner, c.line);
    },
  },

  // ValueStreamFigure
  ValueStream: {
    body0: ROUND,
    iconOffset: 25,
    icon: (b, c) => {
      const x = right(b) - 19,
        y = b.y + 7;
      return line(poly([x, y, x + 10, y, x + 15, y + 5, x + 10, y + 10, x, y + 10, x + 5, y + 5]), c.icon);
    },
    body1: (b, c) => {
      const r = lr(b),
        indent = min(idiv(r.height, 2), idiv(r.width, 2));
      const cy = r.y + idiv(r.height, 2),
        px = r.x + r.width - indent;
      return shape(poly([r.x + 0.5, r.y, r.x + indent, cy, r.x + 0.5, r.y + r.height, px, r.y + r.height, r.x + r.width, cy, px, r.y]), c);
    },
  },

  // CourseOfActionFigure
  CourseOfAction: {
    text1: noMargin,
    body0: ROUND,
    iconOffset: 25,
    icon: (b, c) => {
      const x = right(b) - 17,
        y = b.y + 4,
        tx = x - 5.4,
        ty = y + 9;
      return (
        solid(poly([tx, ty, tx + 6, ty + 1, tx + 3, ty + 6.2]), c.icon) +
        line(arc(x - 7.5, y + 12, 10, 10, 90, 80, false, 2), c.icon, 2) +
        line(
          target(x, y, [
            [2.5, 8],
            [5, 3],
            [6, 1],
          ]),
          c.icon,
          1.2,
        )
      );
    },
    body1: (b, c) => {
      const r = fp(shrink(b), 1.24);
      const rad = min(jround(r.height / 2.5), jround(r.width / 3.1));
      const fw = trunc(rad * 3.1),
        fh = trunc(rad * 2.5);
      const cx = r.x + r.width - rad - idiv(r.width - fw, 2),
        cy = r.y + rad + idiv(r.height - fh, 2);
      const r2 = jround((rad * 2) / 3),
        r3 = jround(rad / 3);
      let svg =
        shape(oval(cx - rad, cy - rad, rad * 2, rad * 2), c) +
        line(oval(cx - r2, cy - r2, 2 * r2, 2 * r2), c.line) +
        solid(oval(cx - r3, cy - r3, 2 * r3, 2 * r3), c.line);
      const x = jround(cx - rad * 2),
        y = jround(cy + rad * 2);
      const hit = intersect(x, y, cx - r3, cy - r3, cx - r3, cy - r3, rad);
      if (hit) {
        const ix = Math.floor(hit[0]),
          iy = Math.floor(hit[1]);
        const al = trunc(r3 * 1.5),
          alw = max(3, idiv(al, 5));
        svg += solid(poly([ix, iy, ix - al, iy - idiv(al, 3), ix - idiv(al, 3), iy + al]), c.line);
        svg += line(poly([x, r.y + r.height - 1, x + idiv(ix - x, 3), iy + idiv(y - iy, 3), ix - alw, iy + alw], false, alw), c.line, alw);
      }
      return svg;
    },
  },

  // StakeholderFigure (type 1: CylinderFigureDelegate)
  Stakeholder: {
    body0: OCT,
    iconOffset: 23,
    icon: (b, c) => {
      const x = right(b) - 20,
        y = b.y + 9;
      return line(`${arc(x, y, 8, 7, 90, 180)} L${pt(x + 11, y + 7)} M${pt(x + 3.5, y)} L${pt(x + 11, y)} ${oval(x + 8, y, 7, 7)}`, c.icon);
    },
    body1: (b, c) => {
      const r = lr(b),
        e = idiv(r.width, 4),
        ex = r.x + r.width - e;
      return (
        shape(arc(r.x, r.y, e, r.height, 90, 180) + arc(ex, r.y, e, r.height, 270, 180, true) + " Z", c) + line(arc(ex, r.y, e, r.height, 90, 180), c.line)
      );
    },
  },

  // DriverFigure
  Driver: {
    text1: noMargin,
    body0: OCT,
    iconOffset: 23,
    icon: (b, c) => {
      const x = right(b) - 20,
        y = b.y + 6;
      const spokes = [
        [-2, 6.5, 15, 6.5],
        [6.5, -2, 6.5, 15],
        [0.5, 0.5, 12.5, 12.5],
        [0.5, 12.5, 12.5, 0.5],
      ];
      return (
        line(
          target(x, y, [
            [5, 3],
            [6, 1],
          ]),
          c.icon,
          1.2,
        ) + line(spokes.map(([a, b2, c2, d]) => poly([x + a, y + b2, x + c2, y + d], false)).join(" "), c.icon)
      );
    },
    body1: (b, c) => {
      const r = fp(b);
      const lw = trunc(sqrt(b.width * b.height) / 20);
      let rad = min(idiv(r.height, 2), idiv(r.width, 2));
      rad -= rad % 2;
      const ar = rad - jround(rad / 10) - idiv(lw, 2);
      const [cx, cy] = centre(r);
      const P = (deg: number) => [jround(cx + rad * cos((deg * PI) / 180)), jround(cy + rad * sin((deg * PI) / 180))];
      const spokes = [
        [...P(225), ...P(45)],
        [cx - rad, cy, cx + rad, cy],
        [...P(135), ...P(315)],
        [cx, cy - rad, cx, cy + rad],
      ];
      const hub = jround(rad / 4);
      return (
        `<path d="${arc(cx - ar, cy - ar, ar * 2, ar * 2, 0, 360, false, lw)} Z" fill="${c.fill}" stroke="${c.line}" stroke-width="${lw}"/>` +
        line(spokes.map((s) => poly(s, false)).join(" "), c.line) +
        solid(oval(cx - hub, cy - hub, 2 * hub, 2 * hub), c.line)
      );
    },
  },

  // AssessmentFigure
  Assessment: {
    text1: noMargin,
    body0: OCT,
    iconOffset: 21,
    icon: (b, c) => {
      const x = right(b) - 15,
        y = b.y + 6;
      return line(`${oval(x, y, 8, 8)} ${poly([x + 2, y + 7, x - 3, y + 12], false)}`, c.icon);
    },
    body1: (b, c) => {
      const r = fp(b);
      const rad = min(jround(r.height / 2.5), jround(r.width / 2.5));
      const f = trunc(rad * 2.5) - 2;
      const cx = r.x + r.width - rad - idiv(r.width - f, 2),
        cy = r.y + rad + idiv(r.height - f, 2);
      let svg = shape(oval(cx - rad, cy - rad, rad * 2, rad * 2), c);
      const x1 = trunc(cx - rad * 2.5),
        y1 = trunc(cy + rad * 2.5);
      const hit = intersect(x1, y1, cx, cy, cx, cy, rad);
      if (hit) svg += line(poly([jround(hit[0]), jround(hit[1] - 1), x1 + rad + 1, y1 - rad - 1], false), c.line);
      return svg;
    },
  },

  // GoalFigure
  Goal: {
    text1: noMargin,
    body0: OCT,
    iconOffset: 22,
    icon: (b, c) =>
      line(
        target(right(b) - 19, b.y + 6, [
          [2.5, 8],
          [5, 3],
          [6, 1],
        ]),
        c.icon,
        1.2,
      ),
    body1: (b, c) => {
      const r = fp(shrink(b));
      let rad = min(idiv(r.height, 2), idiv(r.width, 2));
      rad -= rad % 2;
      const [cx, cy] = centre(r);
      const r2 = jround((rad * 2) / 3 - 0.5),
        r3 = jround(r2 / 3 - 0.5);
      return (
        shape(oval(cx - rad, cy - rad, rad * 2, rad * 2), c) +
        line(oval(cx - r2, cy - r2, 2 * r2, 2 * r2), c.line) +
        solid(oval(cx - r3, cy - r3, 2 * r3, 2 * r3), c.line)
      );
    },
  },

  // OutcomeFigure
  Outcome: {
    text1: noMargin,
    body0: OCT,
    iconOffset: 27,
    icon: (b, c) => {
      const x = right(b) - 24,
        y = b.y + 9;
      const arrow = [
        [6, 7, 15.5, -2.5],
        [13, 0, 14, -5],
        [13, 0, 18, -1],
      ];
      return (
        line(
          target(x, y, [
            [2.5, 8],
            [5, 3],
            [6, 1],
          ]),
          c.icon,
          1.2,
        ) + line(arrow.map(([a, b2, c2, d]) => poly([x + a, y + b2, x + c2, y + d], false)).join(" "), c.icon)
      );
    },
    body1: (b, c) => {
      const r = fp(shrink(b));
      const radius = (q: Box) => min(jround(q.height / 2.2), jround(q.width / 2.2));
      const cen = (q: Box): [number, number] => {
        const rr = radius(q),
          f = trunc(rr * 2.2);
        return [q.x + rr + idiv(q.width - f, 2), q.y + q.height - rr - idiv(q.height - f, 2)];
      };
      const rad = radius(r),
        [cx, cy] = cen(r);
      const r2 = jround((rad * 2) / 3),
        r3 = jround(rad / 3);
      const al = trunc(r3 * 0.8),
        alw = max(2, idiv(al, 6));
      const [tx, ty] = cen({ ...r, width: r.width - 1 });
      const k = 1.2;
      const sx = trunc(cx + k * (rad - al * 1.2)),
        sy = trunc(cy + k * (al * 1.2 - rad));
      const ex = trunc(cx + rad * k),
        ey = trunc(cy - rad * k);
      const shaft = [cx, cy, trunc(cx + rad * k - 0.5 * al), trunc(cy - rad * k + 0.5 * al)];
      const feathers = [sx, sy, ex, ey + al + alw, sx, sy, ex - al - alw, ey];
      return (
        shape(oval(cx - rad, cy - rad, rad * 2, rad * 2), c) +
        line(oval(cx - r2, cy - r2, 2 * r2, 2 * r2) + oval(cx - r3, cy - r3, 2 * r3, 2 * r3), c.line) +
        solid(poly([tx - alw, ty + alw, tx + al, ty, tx, ty - al]), c.line) +
        line([shaft, feathers.slice(0, 4), feathers.slice(4)].map((s) => poly(s, false, alw)).join(" "), c.line, alw)
      );
    },
  },

  // PrincipleFigure
  Principle: {
    body0: OCT,
    iconOffset: 23,
    icon: (b, c) => {
      const x = right(b) - 20,
        y = b.y + 6;
      const bars = [
        [5.5, 2, 9],
        [6.5, 2, 9],
        [5.5, 10.5, 12.5],
        [6.5, 10.5, 12.5],
      ];
      return (
        `${box(x, y, 12, 14, 4)} fill="none" stroke="${c.icon}"/>` +
        line(bars.map(([dx, y1, y2]) => poly([x + dx, y + y1, x + dx, y + y2], false)).join(" "), c.icon)
      );
    },
    body1: (b, c) => {
      const r = fp(shrink(b));
      const fx = idiv(r.width, 24),
        fy = idiv(r.height, 24),
        k = min(fx, fy);
      const { x, y } = r,
        R = x + r.width,
        B = y + r.height;
      const d = `M${pt(x + k, y + k)} C${pt(x + fx * 8, y)} ${pt(x + fx * 16, y)} ${pt(R - k, y + k)} C${pt(R, y + fy * 8)} ${pt(R, y + fy * 16)} ${pt(R - k, B - k)} C${pt(x + fx * 16, B)} ${pt(x + fx * 8, B)} ${pt(x + k, B - k)} C${pt(x, y + fy * 16)} ${pt(x, y + fy * 8)} ${pt(x + k, y + k)} Z`;
      const [cx] = centre(r);
      let w = max(1, jround((r.height - 2) / 20));
      if (w >= idiv(r.width, 2)) w = max(1, idiv(r.width, 4));
      const w8 = jround(0.8 * w);
      return (
        shape(d, c) +
        solid(poly([cx - w, y + 3 * w, cx + w, y + 3 * w, cx + w8, B - 7 * w, cx - w8, B - 7 * w]), c.line) +
        solid(poly([cx + w8, B - 5 * w, cx - w8, B - 5 * w, cx - w8, B - 3 * w, cx + w8, B - 3 * w]), c.line)
      );
    },
  },

  // RequirementFigure (type 1: ParallelogramFigureDelegate)
  Requirement: {
    body0: OCT,
    iconOffset: 22,
    icon: (b, c) => {
      const x = right(b) - 19,
        y = b.y + 8;
      return line(poly([x, y, x + 12, y, x + 8, y + 9, x - 4, y + 9]), c.icon);
    },
    body1: (b, c) => parallelogram(b, c, false),
  },

  // ConstraintFigure (type 1: ParallelogramFigureDelegate with slash)
  Constraint: {
    body0: OCT,
    iconOffset: 23,
    icon: (b, c) => {
      const x = right(b) - 19,
        y = b.y + 8;
      return line(`${poly([x, y, x + 12, y, x + 8, y + 9, x - 4, y + 9])} ${poly([x + 4, y, x, y + 9], false)}`, c.icon);
    },
    body1: (b, c) => parallelogram(b, c, true),
  },

  // MeaningFigure
  Meaning: {
    body0: OCT,
    iconOffset: 19,
    icon: (b, c) => {
      const x = right(b) - 17,
        y = b.y + 8; // icon rect 14×11
      return line(arc(x, y, 8, 6, 60, 149) + arc(x + 3, y, 8, 6, -38, 157) + arc(x, y + 3, 6, 5, -41, -171) + arc(x + 4, y + 2, 6, 6, 7, -136), c.icon);
    },
    body1: (b, c) => {
      const r = fp(b, 5 / 3);
      const gx = r.width / 12,
        gy = r.height / 7;
      const P = (i: number, j: number) => pt(r.x + i * gx, r.y + j * gy);
      const d = `M${P(1, 2)} C${P(0, 0)} ${P(2, 0)} ${P(3, 1)} C${P(4, 0)} ${P(6, 0)} ${P(7, 1)} C${P(8, 0)} ${P(10, 0)} ${P(10, 1)} C${P(12, 0)} ${P(12, 2)} ${P(11, 3)} C${P(12, 3)} ${P(12, 4)} ${P(11, 5)} C${P(11, 7)} ${P(8, 7)} ${P(7, 6)} C${P(6, 7)} ${P(2, 7)} ${P(2, 5)} C${P(0, 5)} ${P(0, 3)} ${P(1, 2)} Z M${P(0.5, 5.5)} C${P(1, 5)} ${P(2, 5.5)} ${P(1.5, 6)} C${P(1, 6.5)} ${P(0, 6)} ${P(0.5, 5.5)} Z`;
      return shape(d, c);
    },
  },

  // ValueFigure
  Value: {
    body0: OCT,
    iconOffset: 21,
    icon: (b, c) => line(oval(right(b) - 19, b.y + 7, 14, 9), c.icon),
    body1: (b, c) => {
      const r = lr(b);
      return shape(oval(r.x, r.y, r.width, r.height), c);
    },
  },

  // WorkPackageFigure
  WorkPackage: {
    body0: ROUND,
    iconOffset: 19,
    icon: (b, c) => {
      const x = right(b) - 17,
        y = b.y + 6;
      return (
        line(`${arc(x, y, 9, 9, 340, 295)} M${pt(x + 4.5, y + 9)} L${pt(x + 11, y + 9)}`, c.icon) +
        solid(poly([x + 11, y + 6, x + 15, y + 9, x + 11, y + 12]), c.icon)
      );
    },
    body1: (b, c) => {
      const r = fp(b, 8 / 7);
      const g = r.width / 8,
        lw = trunc(g),
        rad = trunc(2.5 * g);
      const x0 = r.x + g / 2,
        y0 = r.y + g / 2;
      const px = x0 + rad + 3 * g,
        py = y0 + 2 * rad; // arc ends at 270° (bottom), then the line
      return (
        line(`${arc(x0, y0, rad * 2, rad * 2, -25, 295, false, lw)} L${pt(px, py, lw)}`, c.line, lw, ` stroke-linecap="round" stroke-linejoin="round"`) +
        solid(poly([px, py, px, py - 1.5 * g, px + 2 * g, py, px, py + 1.5 * g], true, lw), c.line)
      );
    },
  },

  // DeliverableFigure
  Deliverable: {
    body0: RECT,
    iconOffset: 21,
    icon: (b, c) => line(deliverablePath(1.5, { x: right(b) - 18, y: b.y + 6, width: 14, height: 10 }, 0.5), c.icon),
    body1: (b, c) => shape(deliverablePath(8, lr(b), 0), c),
  },

  // EventFigure, shared with Business/Application/Technology events
  ImplementationEvent: shared.event,

  // PlateauFigure
  Plateau: {
    text1: noMargin,
    body0: RECT,
    iconOffset: 17,
    icon: (b, c) => {
      const x = right(b) - 20,
        y = b.y + 13;
      return line([0, 1, 2].map((i) => poly([x + 2 * i, y - 3 * i, x + 2 * i + 12, y - 3 * i], false, 2)).join(" "), c.icon, 2);
    },
    body1: (b, c) => {
      const r = fp(b, 5 / 3.5);
      const lw = trunc(max(7, sqrt(r.width * r.height) / 16));
      const s = min(r.width, r.height),
        x = r.x + idiv(r.width - s, 2),
        y = r.y + idiv(r.height - s, 2);
      const s6 = (n: number) => idiv(n * s, 6),
        s4 = (n: number) => idiv(n * s, 4);
      const bars = [
        [x, y + s4(3), x + s - s6(2), y + s4(3)],
        [x + s6(1), y + s4(2), x + s - s6(1), y + s4(2)],
        [x + s6(2), y + s4(1), x + s, y + s4(1)],
      ];
      return line(bars.map((l) => poly(l, false, lw)).join(" "), c.line, lw);
    },
  },

  // GapFigure
  Gap: {
    text1: noMargin,
    body0: RECT,
    iconOffset: 23,
    icon: (b, c) => {
      const x = right(b) - 18,
        y = b.y + 6;
      return line(`${oval(x, y, 13, 13)} ${poly([x - 2, y + 5, x + 15, y + 5], false)} ${poly([x - 2, y + 8, x + 15, y + 8], false)}`, c.icon);
    },
    body1: (b, c) => {
      const r = fp(shrink(b), 5 / 3);
      const wf = 3 * (r.width / 10);
      const cr = r.height < r.width ? min(r.height / 2, wf) : wf;
      const xc = r.x + r.width / 2,
        yc = r.y + r.height / 2;
      const x1 = trunc(xc - 1.5 * cr),
        x2 = trunc(xc + 1.5 * cr),
        y1 = trunc(yc - cr / 4),
        y2 = trunc(yc + cr / 4);
      return shape(oval(xc - cr, yc - cr, cr * 2, cr * 2), c) + line(`${poly([x1, y1, x2, y1], false)} ${poly([x1, y2, x2, y2], false)}`, c.line);
    },
  },

  // GroupingFigure: dashed outline (GroupingUIProvider default line style)
  Grouping: {
    body0: (b, c) => {
      const r = lr(b);
      return `${box(r.x, r.y, r.width, r.height)} fill="${c.fill}" stroke="${c.line}" stroke-dasharray="8 4"/>`;
    },
    icon: (b, c) => {
      const x = right(b) - 17,
        y = b.y + 6;
      return `${box(x, y, 6, 3)} fill="none" stroke="${c.icon}"/>${box(x, y + 3, 13, 7)} fill="none" stroke="${c.icon}"/>`;
    },
    body1: (b, c) => {
      // Tab width: rect.width / 1.4 (Archi widens it to the label width + 8; the label is not known here).
      const r = lr(b),
        tw = trunc(r.width / 1.4),
        th = 18,
        dash = ` stroke-dasharray="8 4"`;
      return (
        `<rect x="${fmt(r.x)}" y="${fmt(r.y)}" width="${tw}" height="${th}" fill="${c.fill}"/>` +
        `${box(r.x, r.y + th, r.width, r.height - th)} fill="${c.fill}" stroke="${c.line}"${dash}/>` +
        line(poly([r.x, r.y + th, r.x, r.y, r.x + tw - 1, r.y, r.x + tw - 1, r.y + th], false), c.line, 1, dash)
      );
    },
    // calculateTextControlBounds (TOP): y += 5 - margin 4 - max(3, leading).
    text1: (b) => ({ ...b, y: b.y - 2 }),
  },

  // LocationFigure
  Location: {
    text1: noMargin,
    body0: RECT,
    iconOffset: 16,
    icon: (b, c) => {
      const x = right(b) - 9,
        y = b.y + 20;
      return line(`${arc(x - 5, y - 15, 10, 10, -20, 220)} L${pt(x, y)} Z`, c.icon);
    },
    body1: (b, c) => {
      const r = fp(b);
      const s = min(r.width, r.height);
      const ym = idiv(r.height - s + 2, 2),
        xc = r.x + idiv(r.width, 2),
        d = idiv(s, 4) * 3;
      return shape(`${arc(xc - d / 2, r.y + ym, d, d, -35, 250)} L${pt(xc, r.y + r.height - ym)} Z`, c);
    },
  },
};
