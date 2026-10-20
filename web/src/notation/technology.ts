// Technology-layer element figures, translated from Archi 5.10
// (com.archimatetool.editor/.../diagram/figures/elements/*Figure.java and delegates).
// Coordinates are Draw2d's integer pixel grid; `P` adds 0.5 so 1-px strokes stay crisp.
import { fmt, rect } from "./shapes";
import type { Box, Colors, Figure } from "./types";
import { shared } from "./business";

// ── helpers ──

const T = Math.trunc; // Java int division / (int) cast
const P = (x: number, y: number) => `${fmt(x + 0.5)},${fmt(y + 0.5)}`;
/** Polyline path from flat [x0, y0, x1, y1, ...]; closed with Z unless `open`. */
const poly = (pts: number[], open = false) => pts.reduce((d, v, i) => (i % 2 ? d + P(pts[i - 1], v) + " " : d + (i ? "L" : "M")), "") + (open ? "" : "Z");

/** SWT `Path.addArc(x, y, w, h, start, extent)` (degrees, counter-clockwise) as a new subpath. */
function arc(x: number, y: number, w: number, h: number, start: number, extent: number): string {
  const rx = w / 2,
    ry = h / 2,
    cx = x + rx,
    cy = y + ry;
  const at = (a: number) => P(cx + rx * Math.cos((a * Math.PI) / 180), cy - ry * Math.sin((a * Math.PI) / 180));
  if (Math.abs(extent) >= 360) return arc(x, y, w, h, start, 180) + " " + arc(x, y, w, h, start + 180, 180).replace(/^M[^A]*/, "");
  const flags = `0 ${Math.abs(extent) > 180 ? 1 : 0} ${extent > 0 ? 0 : 1}`;
  return `M${at(start)} A${fmt(rx)},${fmt(ry)} ${flags} ${at(start + extent)}`;
}
/** Full oval (`drawOval` / `FigureUtils.drawOvalPath`). */
const oval = (x: number, y: number, w: number, h: number) => arc(x, y, w, h, 0, 180) + " " + arc(x, y, w, h, 180, 180).replace(/^M[^A]*/, "");

/** Filled and/or stroked path; SWT defaults: flat caps, miter joins. */
function draw(d: string, fill: string, line: string, width = 1, extra = ""): string {
  return `<path d="${d}" fill="${fill}" stroke="${line}" stroke-width="${width}" stroke-linejoin="miter"${extra ? " " + extra : ""}/>`;
}
const icon = (d: string, c: Colors, width = 1) => draw(d, "none", c.icon, width);

/** `applyLineWidthOffset` at line width 1: bounds shrunk by 1 on the right/bottom. */
const off = (b: Box): Box => ({ x: b.x, y: b.y, width: b.width - 1, height: b.height - 1 });
/** `Rectangle.shrink(n, n)`. */
const shrink = (b: Box, n: number): Box => ({ x: b.x + n, y: b.y + n, width: b.width - 2 * n, height: b.height - 2 * n });

// Text position / alignment of the diagram object (RenderNode carries them on the box).
interface TextPos {
  text_position?: number | null;
  text_alignment?: number | null;
}
const POS_TOP = 0,
  POS_CENTRE = 1,
  ALIGN_LEFT = 1,
  ALIGN_CENTER = 2,
  ALIGN_RIGHT = 4;
const textPos = (b: Box) => (b as Box & TextPos).text_position ?? POS_TOP;
const textAlign = (b: Box) => (b as Box & TextPos).text_alignment ?? ALIGN_CENTER;

/** `AbstractTextControlContainerFigure#getFigurePositionFromTextPosition(rect, ratio)`. */
function figPos(b: Box, r: Box, ratio = 1): Box {
  const n = { ...r };
  if (r.height * ratio <= r.width) {
    n.width = T(r.height * ratio);
    if (textAlign(b) === ALIGN_CENTER) n.x += T((r.width - n.width) / 2);
    else if (textAlign(b) === ALIGN_LEFT) n.x += r.width - n.width;
  } else {
    n.height = T(r.width / ratio);
    if (textPos(b) === POS_TOP) n.y += r.height - n.height;
    else if (textPos(b) === POS_CENTRE) n.y += T((r.height - n.height) / 2);
  }
  return n;
}

/** `getTextControlMarginHeight() == 0` for type 1: undo render.ts' 4-px top/bottom text margin. */
const noMarginH = (b: Box): Box => ({ ...b, y: b.y - 4, height: b.height + 8 });

/** Type 0 icon origin relative to the top-right corner. */
const at = (b: Box, dx: number, dy: number): [number, number] => [b.x + b.width - dx, b.y + dy];

// ── technology-specific figures ──

/** NodeFigure: rectangle / BoxFigureDelegate 3-D box. */
const EDGE = 14;
const node: Figure = {
  body0: rect,
  icon: (b, c) => {
    const [x, y] = at(b, 18, 8);
    return icon(
      poly([x, y, x + 11, y, x + 11, y + 11, x, y + 11]) +
        poly([x - 0.2, y, x + 3.2, y - 3, x + 14, y - 3, x + 14, y + 8, x + 11, y + 11.2], true) +
        poly([x + 11, y, x + 14, y - 3], true),
      c,
    );
  },
  body1: (b, c) => {
    const { x, y, width: w, height: h } = off(b);
    const outline = poly([x, y + EDGE, x + EDGE, y, x + w, y, x + w, y + h - EDGE, x + w - EDGE, y + h, x, y + h]);
    return (
      draw(outline, c.darker, "none") +
      draw(poly([x, y + EDGE, x + w - EDGE, y + EDGE, x + w - EDGE, y + h, x, y + h]), c.fill, "none") +
      draw(outline + poly([x, y + EDGE, x + w - EDGE, y + EDGE, x + w, y], true) + poly([x + w - EDGE, y + EDGE, x + w - EDGE, y + h], true), "none", c.line)
    );
  },
  text1: (b) => {
    const r = { ...b };
    const pos = textPos(b),
      align = textAlign(b);
    if (pos === POS_TOP) r.y += EDGE;
    else if (pos === POS_CENTRE) r.y += EDGE / 2;
    if (align === ALIGN_CENTER || (align === ALIGN_RIGHT && pos !== POS_TOP)) r.width -= EDGE + 1;
    else if (align === ALIGN_RIGHT) r.width -= T((EDGE + 1) / 2);
    return r;
  },
};

/** DeviceFigure: rectangle / rounded screen on a darker stand. */
const device: Figure = {
  body0: rect,
  icon: (b, c) => {
    const [x, y] = at(b, 16, 5);
    return (
      `<rect x="${fmt(x + 0.5)}" y="${fmt(y + 0.5)}" width="11" height="8" rx="1.5" ry="1.5" fill="none" stroke="${c.icon}" stroke-width="1"/>` +
      icon(poly([x - 1, y + 12, x + 2, y + 8, x + 9, y + 8, x + 12, y + 12]), c)
    );
  },
  body1: (b, c) => {
    const r = off(b);
    const hi = T(r.height / 5),
      th = r.height - hi + 1;
    const top = `<rect x="${fmt(r.x + 0.5)}" y="${fmt(r.y + 0.5)}" width="${r.width}" height="${th}" rx="15" ry="15"`;
    const bottom = poly([r.x + 1, r.y + r.height, r.x + 16, r.y + th, r.x + r.width - 15, r.y + th, r.x + r.width - 1, r.y + r.height]);
    return (
      `${top} fill="${c.fill}" stroke="none"/>` +
      draw(bottom, c.darker, "none") +
      `${top} fill="none" stroke="${c.line}" stroke-width="1"/>` +
      draw(bottom, "none", c.line)
    );
  },
};

/** SystemSoftwareFigure: rectangle / two offset circles. */
const systemSoftware: Figure = {
  body0: rect,
  icon: (b, c) => {
    const [x, y] = at(b, 17, 7);
    return icon(`${oval(x, y, 11, 11)} ${arc(x + 2, y - 2, 11, 11, -60, 210)}`, c);
  },
  body1: (b, c) => {
    const r = figPos(b, b);
    const d = T(r.width / 3) * 2;
    const x1 = r.x + T((r.width - d) / 4),
      x2 = x1 + T(d / 6);
    const y1 = r.y + T((r.height - d) / 2),
      y2 = y1 + T(d / 6);
    return draw(oval(x2, y1, d, d), c.fill, c.line) + draw(oval(x1, y2, d, d), c.fill, c.line);
  },
};

/** DistributionNetworkFigure / PathFigure type 1: double arrow, filled band or dashed line. */
function networkArrow(b: Box, c: Colors, dashed: boolean): string {
  const r = figPos(b, b, 5 / 3);
  const lw = T(Math.max(3, Math.sqrt(b.width * b.height) / 24));
  const s = shrink(r, lw);
  const size = Math.min(s.height, T(s.width / (1 + 0.5) / 2));
  const aw = T(size * 0.5),
    ah = size;
  const cy = s.y + T(s.height / 2),
    x2 = s.x + s.width,
    d5 = T(ah / 5);
  const ly1 = cy - d5,
    ly2 = cy + d5,
    lx1 = s.x + d5,
    lx2 = x2 - d5;
  const round = `stroke-linecap="round"`;
  const arrows =
    poly([s.x + aw, cy - T(ah / 2), s.x, cy, s.x + aw, cy + T(ah / 2)], true) + poly([x2 - aw, cy - T(ah / 2), x2, cy, x2 - aw, cy + T(ah / 2)], true);
  if (dashed) {
    return draw(arrows, "none", c.line, lw, round) + draw(poly([s.x, cy, x2, cy], true), "none", c.line, lw, `stroke-dasharray="${lw * 2} ${lw}"`);
  }
  return (
    draw(poly([lx1, ly1, lx2, ly1, x2, cy, lx2, ly2, lx1, ly2, s.x, cy]), c.fill, "none") +
    draw(arrows, "none", c.line, lw, round) +
    draw(poly([lx1, ly1, lx2, ly1], true) + poly([lx1, ly2, lx2, ly2], true), "none", c.line, lw, round)
  );
}

/** Arrow heads shared by the Path and DistributionNetwork icons. */
const arrowHeads = (x: number, y: number) => poly([x + 4, y - 5, x - 1, y, x + 4, y + 5], true) + poly([x + 11, y - 5, x + 16, y, x + 11, y + 5], true);

/** PathFigure: rectangle / dashed double arrow. */
const pathFig: Figure = {
  body0: rect,
  icon: (b, c) => {
    const [x, y] = at(b, 20, 10);
    return icon(
      poly([x + 2.5, y, x + 4.5, y], true) + poly([x + 6.5, y, x + 8.5, y], true) + poly([x + 10.5, y, x + 12.5, y], true) + arrowHeads(x, y),
      c,
      1.5,
    );
  },
  iconOffset: 22,
  body1: (b, c) => networkArrow(b, c, true),
};

/** DistributionNetworkFigure: rectangle / double arrow with a filled band. */
const distributionNetwork: Figure = {
  body0: rect,
  icon: (b, c) => {
    const [x, y] = at(b, 20, 12);
    return icon(poly([x + 1, y - 2, x + 14, y - 2], true) + poly([x + 1, y + 2, x + 14, y + 2], true) + arrowHeads(x, y), c, 1.2);
  },
  iconOffset: 22,
  body1: (b, c) => networkArrow(b, c, false),
};

/** CommunicationNetworkFigure: rectangle / four blobs joined by thick lines. */
const communicationNetwork: Figure = {
  body0: rect,
  icon: (b, c) => {
    const [x, y] = at(b, 18, 14);
    return icon(
      `${oval(x, y, 5, 5)} ${oval(x + 2, y - 8, 5, 5)} ${oval(x + 10, y - 8, 5, 5)} ${oval(x + 8, y, 5, 5)} ` +
        poly([x + 3, y, x + 4, y - 3], true) +
        poly([x + 11, y, x + 12, y - 3], true) +
        poly([x + 5, y + 2.5, x + 8, y + 2.5], true) +
        poly([x + 7, y - 5.5, x + 10, y - 5.5], true),
      c,
    );
  },
  iconOffset: 22,
  body1: (b, c) => {
    const r = figPos(b, b);
    const max = Math.min(r.width, r.height);
    const bd = T(Math.max(10, Math.sqrt(r.width * r.height) / 7)),
      br = bd / 2;
    const lw = T(bd / 4),
      ho = T(max / 4),
      wo = T(max / 3);
    const x = r.x + T(r.width / 2) - wo,
      y = r.y + T(r.height / 2) - ho,
      w = wo * 2,
      h = ho * 2,
      ind = w / 5;
    const blobs = [oval(x, y + h - bd, bd, bd), oval(x + w - ind - bd, y + h - bd, bd, bd), oval(x + ind, y, bd, bd), oval(x + w - bd, y, bd, bd)];
    const x1 = x + br,
      y1 = y + h - br;
    return (
      draw(blobs.join(" "), c.line, "none") +
      draw(poly([x1, y1, x1 + w - ind - bd, y1, x + w - br, y + br, x + ind + br, y + br, x1, y1], true), "none", c.line, lw)
    );
  },
};

/** ArtifactFigure: rectangle / page with a darker dog-ear. */
const FOLD = 18;
const artifact: Figure = {
  body0: rect,
  icon: (b, c) => {
    const [x, y] = at(b, 16, 6);
    return icon(poly([x, y, x + 7, y, x + 12, y + 5, x + 12, y + 15, x, y + 15, x, y - 0.5], true) + poly([x + 7, y, x + 7, y + 5, x + 12, y + 5], true), c);
  },
  iconOffset: 22,
  body1: (b, c) => {
    const { x, y, width: w, height: h } = off(b);
    const main = poly([x, y, x + w - FOLD, y, x + w, y + FOLD, x + w, y + h, x, y + h]);
    return (
      draw(main, c.fill, "none") +
      draw(poly([x + w - FOLD, y, x + w, y + FOLD, x + w - FOLD, y + FOLD]), c.darker, "none") +
      draw(main + poly([x + w, y + FOLD, x + w - FOLD, y + FOLD, x + w - FOLD, y], true), "none", c.line)
    );
  },
  // Default calculateTextControlBounds: iconOffset 22 also applies to type 1.
  text1: (b) => {
    const inset = 22 - 4;
    if (textPos(b) !== POS_TOP) return b;
    if (textAlign(b) === ALIGN_CENTER) return { ...b, x: b.x + inset, width: b.width - 2 * inset };
    return textAlign(b) === ALIGN_RIGHT ? { ...b, width: b.width - inset } : b;
  },
};

/** EquipmentFigure: cogs built from `drawIconCog` (icon) and `getPathShape` (type 1). */
function cog(cx: number, cy: number, segs: number, r1: number, r2: number, r3: number): string {
  const half = Math.PI / (2 * segs),
    delta = half / 4;
  const pt = (r: number, t: number) => [cx + Math.round(r * Math.cos(t)), cy + Math.round(-r * Math.sin(t))];
  const pts: number[] = [];
  for (let i = 0; i < segs; i++) {
    const a = (2 * Math.PI * i) / segs;
    pts.push(...pt(r2, a - half), ...pt(r3, a - half + delta), ...pt(r3, a + half - delta), ...pt(r2, a + half));
  }
  return poly(pts) + " " + oval(cx - r1, cy - r1, 2 * r1, 2 * r1);
}

function gearPath(x: number, y: number, size: number): string {
  const cx = x + T(size / 2),
    cy = y + T(size / 2);
  const rot = ([px, py]: number[], deg: number) => {
    const a = (deg * Math.PI) / 180,
      dx = px - cx,
      dy = py - cy;
    return [dx * Math.cos(a) - dy * Math.sin(a) + cx, dx * Math.sin(a) + dy * Math.cos(a) + cy];
  };
  const first = [x + T(size / 2), y];
  let p1 = rot(first, 14);
  let p2 = rot(rot([x + T(size / 2) - size / 5.9, y + size / 6.5], 22), 23);
  const pts = [...first, ...p1, ...p2];
  p2 = rot(p2, 22);
  pts.push(...p2);
  for (let i = 0; i < 7; i++) {
    p1 = rot(p1, 31);
    pts.push(...p1);
    p1 = rot(p1, 14);
    pts.push(...p1);
    p2 = rot(p2, 23);
    pts.push(...p2);
    p2 = rot(p2, 22);
    pts.push(...p2);
  }
  return poly(pts);
}

const equipment: Figure = {
  body0: rect,
  icon: (b, c) => {
    const [x, y] = at(b, 19, 17);
    return icon(cog(x + 5, y + 3, 8, 3, 6, 8) + " " + cog(x + 10, y - 8, 6, 2, 4, 5), c);
  },
  iconOffset: 22,
  body1: (b, c) => {
    const r = figPos(b, shrink(b, 2));
    const xc = r.x + T(r.width / 2),
      yc = r.y + T(r.height / 2),
      m = Math.min(r.width, r.height);
    const w1 = T((m * 2) / 3),
      w2 = T(m / 2);
    const g1: [number, number, number] = [xc - T((w1 * 2) / 3), yc - T(w1 / 2) + T(w1 / 4), w1];
    const g2: [number, number, number] = [xc, T(yc - w2 * Math.fround(0.96)), w2];
    const hole = ([x, y, w]: number[]) => oval(x + T(w / 3), y + T(w / 3), T(w / 3), T(w / 3));
    return (
      draw(gearPath(...g1), c.fill, "none") +
      draw(gearPath(...g2), c.fill, "none") +
      draw(`${gearPath(...g1)} ${gearPath(...g2)} ${hole(g1)} ${hole(g2)}`, "none", c.line)
    );
  },
  text1: noMarginH,
};

/** FacilityFigure: rectangle / factory with a saw-tooth roof. */
const facility: Figure = {
  body0: rect,
  icon: (b, c) => {
    const [x, y] = at(b, 19, 17);
    return icon(
      poly([x, y, x + 15, y, x + 15, y - 6, x + 11, y - 3, x + 11, y - 6, x + 7, y - 3, x + 7, y - 6, x + 3, y - 3, x + 3, y - 12, x, y - 12]),
      c,
      1.2,
    );
  },
  body1: (b, c) => {
    const r = figPos(b, off(b));
    const s = Math.min(r.width, r.height);
    const x = r.x + T((r.width - s) / 2),
      y = r.y + T((r.height - s) / 2);
    const xt = T(s / 4) + T(s / 20),
      yt = T(s / 5),
      ym = y + s / 2,
      x2 = x + s;
    return draw(
      poly([x, y, x, y + s, x2, y + s, x2, ym, x2 - xt, ym + yt, x2 - xt, ym, x2 - 2 * xt, ym + yt, x2 - 2 * xt, ym, x2 - 3 * xt, ym + yt, x2 - 3 * xt, y]),
      c.fill,
      c.line,
    );
  },
  text1: noMarginH,
};

/** MaterialFigure: rectangle / hexagon with three inner strokes. */
const material: Figure = {
  body0: rect,
  icon: (b, c) => {
    const [x, y] = at(b, 12, 12);
    return icon(
      poly([x + 4, y - 7, x - 4, y - 7, x - 8, y, x - 5, y + 7, x + 4, y + 7, x + 8, y]) +
        poly([x - 2, y - 5, x - 5.3, y + 0.5], true) +
        poly([x - 3.7, y + 4.5, x + 3, y + 4.5], true) +
        poly([x + 5, y + 0.5, x + 2, y - 5], true),
      c,
      1.2,
    );
  },
  iconOffset: 22,
  body1: (b, c) => {
    const r = figPos(b, shrink(b, 1), 10 / 9);
    let fw = r.width,
      fh = r.height;
    if (r.width <= r.height) fh = r.width - T(r.width / 10);
    else fw = Math.min(r.height + T(r.width / 10), r.width);
    const x = r.x + T((r.width - fw) / 2),
      y = r.y + T((r.height - fh) / 2);
    const hex = poly([x + T(fw / 4), y, x, y + T(fh / 2), x + T(fw / 4), y + fh, x + T((3 * fw) / 4), y + fh, x + fw, y + T(fh / 2), x + T((3 * fw) / 4), y]);
    const lines =
      poly([x + T((3 * fw) / 8), y + T(fh / 10), x + T(fw / 6), y + T(fh / 2)], true) +
      poly([x + T(fw / 3), y + fh - T(fh / 7), x + fw - T(fw / 3), y + fh - T(fh / 7)], true) +
      poly([x + fw - T((3 * fw) / 8), y + T(fh / 10), x + fw - T(fw / 6), y + T(fh / 2)], true);
    return draw(hex, c.fill, c.line) + draw(lines, "none", c.line);
  },
  text1: noMarginH,
};

export const technology: Record<string, Figure> = {
  Node: node,
  Device: device,
  SystemSoftware: systemSoftware,
  TechnologyCollaboration: shared.collaboration,
  TechnologyInterface: shared.iface,
  Path: pathFig,
  CommunicationNetwork: communicationNetwork,
  TechnologyFunction: shared.func,
  TechnologyProcess: shared.process,
  TechnologyInteraction: shared.interaction,
  TechnologyEvent: shared.event,
  TechnologyService: shared.service,
  Artifact: artifact,
  Equipment: equipment,
  Facility: facility,
  DistributionNetwork: distributionNetwork,
  Material: material,
};
