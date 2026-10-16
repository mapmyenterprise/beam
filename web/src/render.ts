// SVG rendering of a RenderView produced by the Rust core, following Archi's figures
// (knowledge/archi-internals/rendering.md). Element shapes and icons live in ./notation.

import { t } from "./i18n";
import { darker, defaultFill, derivedLine, figureFor, type Box, type Colors } from "./notation";
import { fmt, inner } from "./notation/shapes";

export interface RenderNode {
  id: string;
  kind: string;
  element_kind: string | null;
  element_id: string | null;
  parent_id: string | null;
  name: string;
  x: number;
  y: number;
  width: number;
  height: number;
  depth: number;
  fill_color: string | null;
  line_color: string | null;
  font_color: string | null;
  figure_type: number;
  text_alignment: number | null;
  text_position: number | null;
  /** Image shown (archive path), as Archi picks it (core view.rs). */
  image: string | null;
  /** 0..8 top-left .. bottom-right row by row, 9 = fill. */
  image_position: number;
  image_size: [number, number] | null;
  /** The text drawn (label expression result, else the name). */
  label: string;
  /** Not allowed by the view's viewpoint: drawn faded, like Archi. */
  ghost: boolean;
}

export interface RenderConnection {
  id: string;
  kind: string;
  /** Source / target diagram object ids. */
  source_id: string;
  target_id: string;
  /** Stored bendpoints: `points` = source anchor, bendpoints…, target anchor. */
  bendpoints: number;
  relationship_kind: string | null;
  relationship_id: string | null;
  name: string;
  points: [number, number][];
  line_color: string | null;
  access_type: number;
  directed: boolean;
  strength: string | null;
  /** The text drawn on the line: empty when the name is hidden, else the label expression result or the name. */
  label: string;
  /** Its relationship or an end is not allowed by the view's viewpoint. */
  ghost: boolean;
}

export interface RenderView {
  id: string;
  name: string;
  /** Viewpoint id as stored, `""` = none. */
  viewpoint: string;
  nodes: RenderNode[];
  connections: RenderConnection[];
}

export interface RenderOptions {
  /** Relationship ids that break Archi's rules (drawn red). */
  invalid?: Set<string>;
  /** Selected diagram object / connection ids. */
  selected?: Set<string>;
  /** Source object while the connect tool waits for a target. */
  connectSource?: string | null;
  /** URL for an image archive path (blob URL), if loaded. */
  imageUrl?: (path: string) => string | undefined;
  /** Minimum drawing size in model units, e.g. the visible canvas area. */
  minWidth?: number;
  minHeight?: number;
  /** Zoom factor: the SVG is `scale` times the model size (viewBox stays in model units). */
  scale?: number;
  /** Grid spacing to draw behind the figures (`null`/absent = no grid). */
  grid?: number | null;
  /** Alignment guides the dragged figure snapped to (absolute model coordinates). */
  guides?: { vertical: boolean; at: number }[];
  /** Equal gaps the dragged figure snapped to (beyond Archi): drawn as measured markers. */
  gaps?: { horizontal: boolean; from: number; to: number; at: number }[];
}

export const HANDLE = 8;

const SVG_NS = "http://www.w3.org/2000/svg";

// Archi default view font: Segoe UI 9 pt = 12 px at 96 DPI (FontFactory).
const FONT = `12px "Segoe UI", system-ui, sans-serif`;
const LINE_HEIGHT = 16;
const TEXT_MARGIN = 4;
const ALIGN_LEFT = 1;
const ALIGN_CENTER = 2;
const ALIGN_RIGHT = 4;
const POS_TOP = 0;
const POS_CENTRE = 1;

// Viewpoint ghosting (knowledge/archi-internals/diagram-model.md §9.1): fill alpha min(100, alpha)
// and line alpha 100 of 255, icon light grey, text and connections in the disabled grey.
const GHOST_ALPHA = fmt(100 / 255);
const GHOST_ICON = "#c0c0c0";
const GHOST_TEXT = "#a0a0a0";

function el<K extends keyof SVGElementTagNameMap>(tag: K, attrs: Record<string, string | number>): SVGElementTagNameMap[K] {
  const e = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
  return e;
}

/** Parse figure markup (strings from ./notation) into a group. */
function markup(svg: string): SVGGElement {
  const g = el("g", {});
  g.innerHTML = svg;
  return g;
}

let measureCtx: CanvasRenderingContext2D | null = null;
function textWidth(s: string): number {
  measureCtx ??= document.createElement("canvas").getContext("2d");
  if (!measureCtx) return s.length * 6.5;
  measureCtx.font = FONT;
  return measureCtx.measureText(s).width;
}

/** Soft word wrap like Draw2d's TextFlow: break at spaces, split words that don't fit. */
function wrap(text: string, width: number): string[] {
  const lines: string[] = [];
  for (const para of text.split(/\r?\n/)) {
    let line = "";
    for (const word of para.split(/\s+/).filter(Boolean)) {
      const candidate = line ? `${line} ${word}` : word;
      if (textWidth(candidate) <= width || !line) {
        line = candidate;
      } else {
        lines.push(line);
        line = word;
      }
      // A single word wider than the box is broken by characters ("Representatio" / "n").
      while (textWidth(line) > width && line.length > 1) {
        let cut = line.length - 1;
        while (cut > 1 && textWidth(line.slice(0, cut)) > width) cut--;
        lines.push(line.slice(0, cut));
        line = line.slice(cut);
      }
    }
    lines.push(line);
  }
  return lines;
}

function drawText(g: SVGGElement, text: string, area: Box, align: number, position: number, color: string) {
  if (!text) return;
  const box = { x: area.x + TEXT_MARGIN, y: area.y + TEXT_MARGIN, width: area.width - 2 * TEXT_MARGIN, height: area.height - 2 * TEXT_MARGIN };
  const lines = wrap(text, Math.max(box.width, 1));
  const total = lines.length * LINE_HEIGHT;
  const top = position === POS_TOP ? box.y : position === POS_CENTRE ? box.y + (box.height - total) / 2 : box.y + box.height - total;
  const anchor = align === ALIGN_LEFT ? "start" : align === ALIGN_RIGHT ? "end" : "middle";
  const x = align === ALIGN_LEFT ? box.x : align === ALIGN_RIGHT ? box.x + box.width : box.x + box.width / 2;
  lines.forEach((line, i) => {
    const t = el("text", { x: fmt(x), y: fmt(top + i * LINE_HEIGHT + 12), "text-anchor": anchor, fill: color });
    t.textContent = line;
    g.appendChild(t);
  });
}

// ── non-ArchiMate figures ──

function groupFigure(n: RenderNode, c: Colors): string {
  // GroupFigure TABBED: tab = max(w/2, textWidth + 8) capped at w, height max(18, font height).
  const r = inner(n);
  const tabW = Math.min(r.width, Math.max(r.width / 2, textWidth(n.label) + 8));
  const tabH = 18;
  return (
    `<rect x="${fmt(r.x)}" y="${fmt(r.y)}" width="${fmt(tabW)}" height="${tabH}" fill="${c.darker}" stroke="${c.line}"/>` +
    `<rect x="${fmt(r.x)}" y="${fmt(r.y + tabH)}" width="${fmt(r.width)}" height="${fmt(r.height - tabH)}" fill="${c.fill}" stroke="${c.line}"/>`
  );
}

function noteFigure(n: RenderNode, c: Colors): string {
  // NoteFigure DOGEAR: bottom-right corner cut by 13 px.
  const r = inner(n);
  const x2 = r.x + r.width;
  const y2 = r.y + r.height;
  return `<path d="M${fmt(r.x)},${fmt(r.y)} H${fmt(x2)} V${fmt(y2 - 13)} L${fmt(x2 - 13)},${fmt(y2)} H${fmt(r.x)} Z" fill="${c.fill}" stroke="${c.line}"/>`;
}

/**
 * Archi's iconic image: pixel size at one of nine positions (flush to the edges), or FILL (9)
 * covering the figure with its aspect ratio kept; clipped to the figure.
 */
function drawImage(g: SVGGElement, n: RenderNode, url: string) {
  const [iw, ih] = n.image_size ?? [32, 32];
  const clipId = `clip-${n.id}`;
  const clip = el("clipPath", { id: clipId });
  clip.appendChild(el("rect", { x: n.x, y: n.y, width: n.width, height: n.height }));
  const box = el("g", { class: "figure-image", "clip-path": `url(#${clipId})` });
  if (n.image_position === 9) {
    box.appendChild(el("image", { href: url, x: n.x, y: n.y, width: n.width, height: n.height, preserveAspectRatio: "xMidYMid slice" }));
  } else {
    const col = n.image_position % 3;
    const row = Math.floor(n.image_position / 3);
    const x = col === 0 ? 0 : col === 1 ? (n.width - iw) / 2 : n.width - iw;
    const y = row === 0 ? 0 : row === 1 ? (n.height - ih) / 2 : n.height - ih;
    box.appendChild(el("image", { href: url, x: fmt(n.x + x), y: fmt(n.y + y), width: iw, height: ih }));
  }
  g.append(clip, box);
}

function drawNode(n: RenderNode, hasChildren: boolean, imageUrl?: (path: string) => string | undefined): SVGGElement {
  // data-bounds: absolute model geometry "x y width height", for tests.
  const g = el("g", { class: "node", "data-id": n.id, "data-name": n.name, "data-bounds": `${n.x} ${n.y} ${n.width} ${n.height}` });
  const fill = n.fill_color ?? defaultFill(n.element_kind, n.kind);
  const colors: Colors = { fill, line: n.line_color ?? derivedLine(fill), darker: darker(fill), icon: n.ghost ? GHOST_ICON : "#000000" };
  const fontColor = n.ghost ? GHOST_TEXT : (n.font_color ?? "#000000");
  if (n.ghost) g.classList.add("ghost");

  if (n.element_kind === "Junction") {
    g.appendChild(el("circle", { cx: n.x + n.width / 2, cy: n.y + n.height / 2, r: n.width / 2, fill: n.fill_color ?? "#000000" }));
    return g;
  }
  if (n.kind === "Group") {
    g.appendChild(markup(groupFigure(n, colors)));
    drawText(g, n.label, { x: n.x, y: n.y - 1, width: n.width, height: 18 }, n.text_alignment ?? ALIGN_LEFT, POS_TOP, fontColor);
    return g;
  }
  const url = n.image ? imageUrl?.(n.image) : undefined;
  if (n.kind === "DiagramModelImage") {
    // Image object: the picture stretched to the bounds, no border (Archi's render).
    if (url) g.appendChild(el("image", { href: url, x: n.x, y: n.y, width: n.width, height: n.height, preserveAspectRatio: "none" }));
    else
      g.appendChild(
        el("rect", { x: n.x + 0.5, y: n.y + 0.5, width: n.width - 1, height: n.height - 1, fill: "#ffffff", stroke: "#c0c0c0", "stroke-dasharray": "4 3" }),
      );
    return g;
  }
  if (n.kind === "Note") {
    g.appendChild(markup(noteFigure(n, colors)));
    drawText(g, n.label, n, n.text_alignment ?? ALIGN_LEFT, n.text_position ?? POS_TOP, fontColor);
    return g;
  }

  const fig = figureFor(n.element_kind ?? "");
  const type1 = n.figure_type === 1 && fig.body1 !== undefined;
  let svg = type1 ? fig.body1!(n, colors) : fig.body0(n, colors);
  // An image replaces the corner icon (Archi hides the icon when the figure shows an image).
  if (!type1 && fig.icon && !url) svg += fig.icon(n, colors);
  const body = markup(svg);
  // Ghosted: fill and outline (icon included) at alpha 100; an image keeps full alpha (Archi).
  if (n.ghost) {
    body.setAttribute("fill-opacity", GHOST_ALPHA);
    body.setAttribute("stroke-opacity", GHOST_ALPHA);
  }
  g.appendChild(body);
  if (url) drawImage(g, n, url);

  const leftByDefault = n.element_kind === "Grouping";
  const align = n.text_alignment ?? (leftByDefault ? ALIGN_LEFT : ALIGN_CENTER);
  const position = n.text_position ?? POS_TOP;
  let area: Box = { x: n.x, y: n.y, width: n.width, height: n.height };
  if (type1) {
    area = fig.text1?.(area) ?? area;
  } else if (fig.icon && position === POS_TOP) {
    // calculateTextControlBounds: keep text clear of the corner icon.
    const inset = (fig.iconOffset ?? 20) - 4;
    if (align === ALIGN_CENTER) area = { ...area, x: area.x + inset, width: area.width - 2 * inset };
    else area = { ...area, width: area.width - inset };
  }
  // A container's label stays at the top; that is Archi's default anyway (TOP).
  void hasChildren;
  drawText(g, n.label, area, align, position, fontColor);
  return g;
}

// ── connections ──

type Pt = [number, number];

/**
 * Draw2d decoration: `template` points (x ≤ 0 points back along the line) scaled by `scale`,
 * placed at `tip` and rotated to face away from `ref` (the neighbouring point).
 */
function decoration(tip: Pt, ref: Pt, template: Pt[], scale: Pt): Pt[] {
  const angle = Math.atan2(tip[1] - ref[1], tip[0] - ref[0]);
  const cos = Math.cos(angle);
  const sin = Math.sin(angle);
  return template.map(([x, y]) => {
    const sx = x * scale[0];
    const sy = y * scale[1];
    return [tip[0] + sx * cos - sy * sin, tip[1] + sx * sin + sy * cos];
  });
}

const ARROW: Pt[] = [
  [0, 0],
  [-1, 1],
  [-1, -1],
]; // Draw2d TRIANGLE_TIP
const DIAMOND: Pt[] = [
  [0, 0],
  [-2, 2],
  [-4, 0],
  [-2, -2],
];

const polygon = (pts: Pt[], fill: string, stroke: string) =>
  `<polygon points="${pts.map((p) => p.map(fmt).join(",")).join(" ")}" fill="${fill}" stroke="${stroke}" stroke-width="1"/>`;
const polyline = (pts: Pt[], stroke: string) =>
  `<polyline points="${pts.map((p) => p.map(fmt).join(",")).join(" ")}" fill="none" stroke="${stroke}" stroke-width="1"/>`;

interface ConnStyle {
  dash?: string;
  source?: (tip: Pt, ref: Pt, color: string) => string;
  target?: (tip: Pt, ref: Pt, color: string) => string;
}

const filledArrow = (tip: Pt, ref: Pt, color: string) => polygon(decoration(tip, ref, ARROW, [7, 3]), color, color);
const openArrow = (tip: Pt, ref: Pt, color: string) =>
  polyline(
    decoration(
      tip,
      ref,
      [
        [-1, 1],
        [0, 0],
        [-1, -1],
      ],
      [7, 3],
    ),
    color,
  );
const hollowTriangle = (tip: Pt, ref: Pt, color: string) => polygon(decoration(tip, ref, ARROW, [10, 7]), "#ffffff", color);
const diamond = (hollow: boolean) => (tip: Pt, ref: Pt, color: string) => polygon(decoration(tip, ref, DIAMOND, [5, 3]), hollow ? "#ffffff" : color, color);
const ball = (tip: Pt, ref: Pt, color: string) => {
  // BallEndpoint: radius 3, centre pulled back 3 px from the end.
  const [cx, cy] = decoration(tip, ref, [[-3, 0]], [1, 1])[0];
  return `<circle cx="${fmt(cx)}" cy="${fmt(cy)}" r="3" fill="${color}" stroke="${color}"/>`;
};
const halfArrow = (tip: Pt, ref: Pt, color: string) =>
  polyline(
    decoration(
      tip,
      ref,
      [
        [-1, -1],
        [0, 0],
      ],
      [9, 4],
    ),
    color,
  );

function connectionStyle(c: RenderConnection): ConnStyle {
  switch (c.relationship_kind) {
    case "CompositionRelationship":
      return { source: diamond(false) };
    case "AggregationRelationship":
      return { source: diamond(true) };
    case "AssignmentRelationship":
      return { source: ball, target: filledArrow };
    case "RealizationRelationship":
      return { dash: "2 2", target: hollowTriangle };
    case "SpecializationRelationship":
      return { target: hollowTriangle };
    case "ServingRelationship":
      return { target: openArrow };
    case "AccessRelationship": {
      // IAccessRelationship: 0 write (default), 1 read, 2 unspecified, 3 read/write.
      const read = c.access_type === 1 || c.access_type === 3;
      const write = c.access_type === 0 || c.access_type === 3;
      return { dash: "2 2", source: read ? openArrow : undefined, target: write ? openArrow : undefined };
    }
    case "InfluenceRelationship":
      return { dash: "6 3", target: openArrow };
    case "TriggeringRelationship":
      return { target: filledArrow };
    case "FlowRelationship":
      return { dash: "6 3", target: filledArrow };
    case "AssociationRelationship":
      return { target: c.directed ? halfArrow : undefined };
    default:
      return {};
  }
}

function drawConnection(svg: SVGSVGElement, c: RenderConnection, invalid: boolean, selected: boolean) {
  const color = invalid ? "#dc2626" : selected ? "#2563eb" : c.ghost ? GHOST_TEXT : (c.line_color ?? "#000000");
  const style = connectionStyle(c);
  const pts = c.points as Pt[];
  const points = pts.map((p) => p.map(fmt).join(",")).join(" ");
  const g = el("g", { class: ["conn", invalid ? "invalid" : "", selected ? "selected" : "", c.ghost ? "ghost" : ""].filter(Boolean).join(" ") });
  const line = el("polyline", { points, fill: "none", stroke: color, "stroke-width": invalid || selected ? 2 : 1 });
  if (style.dash) line.setAttribute("stroke-dasharray", style.dash);
  g.appendChild(line);
  let deco = "";
  if (style.source && pts.length > 1) deco += style.source(pts[0], pts[1], color);
  if (style.target && pts.length > 1) deco += style.target(pts[pts.length - 1], pts[pts.length - 2], color);
  if (deco) g.appendChild(markup(deco));
  svg.appendChild(g);

  // Wide transparent twin for easier clicking.
  const hit = el("polyline", { class: "conn-hit", points, "data-id": c.id });
  const title = el("title", {});
  title.textContent = (invalid ? t("Invalid: ") : "") + (c.relationship_kind ?? c.kind).replace(/Relationship$/, "") + (c.name ? ` "${c.name}"` : "");
  hit.appendChild(title);
  svg.appendChild(hit);

  // Label at the middle of the polyline (ConnectionLocator MIDDLE), as the core composed it.
  const text = c.label;
  if (text) {
    const lengths = pts.slice(1).map((p, i) => Math.hypot(p[0] - pts[i][0], p[1] - pts[i][1]));
    let half = lengths.reduce((a, b) => a + b, 0) / 2;
    let i = 0;
    while (i < lengths.length - 1 && half > lengths[i]) half -= lengths[i++];
    const f = lengths[i] ? half / lengths[i] : 0;
    const mx = pts[i][0] + (pts[i + 1][0] - pts[i][0]) * f;
    const my = pts[i][1] + (pts[i + 1][1] - pts[i][1]) * f;
    // CLIPPED label strategy: the line is cut where the label sits.
    const w = textWidth(text) + 2;
    g.appendChild(el("rect", { x: fmt(mx - w / 2), y: fmt(my - 8), width: fmt(w), height: 16, fill: "#ffffff", class: "label-bg" }));
    const t = el("text", { x: fmt(mx), y: fmt(my + 4), "text-anchor": "middle", fill: c.ghost ? GHOST_TEXT : "#000000" });
    t.textContent = text;
    g.appendChild(t);
  }
}

/**
 * GEF's HierarchicalGridLayer as Archi uses it: a dot at every grid point (minor grid, alpha 70,
 * left out below 70 % zoom) and solid lines every 10 grid cells (major grid, alpha 30), in the
 * default foreground colour (black).
 */
function gridLayer(size: number, width: number, height: number, scale: number): SVGGElement {
  const g = el("g", { class: "grid", "pointer-events": "none" });
  const defs = el("defs", {});
  const major = size * 10;
  if (scale >= 0.7) {
    const minor = el("pattern", { id: "grid-minor", width: size, height: size, patternUnits: "userSpaceOnUse" });
    minor.appendChild(el("rect", { x: 0, y: 0, width: 1, height: 1, fill: "#000", "fill-opacity": fmt(70 / 255) }));
    defs.appendChild(minor);
    g.appendChild(el("rect", { x: 0, y: 0, width, height, fill: "url(#grid-minor)" }));
  }
  if (major * scale > 5) {
    const lines = el("pattern", { id: "grid-major", width: major, height: major, patternUnits: "userSpaceOnUse" });
    lines.appendChild(el("path", { d: `M0.5,0 V${major} M0,0.5 H${major}`, stroke: "#000", "stroke-opacity": fmt(30 / 255), "stroke-width": 1, fill: "none" }));
    defs.appendChild(lines);
    g.appendChild(el("rect", { x: 0, y: 0, width, height, fill: "url(#grid-major)" }));
  }
  g.prepend(defs);
  return g;
}

/** Draws a view. Hit-testing relies on `data-id` (nodes, connections) and `data-handle` (resize). */
export function renderSvg(view: RenderView, opts: RenderOptions = {}): SVGSVGElement {
  const invalid = opts.invalid ?? new Set<string>();
  const selected = opts.selected ?? new Set<string>();
  const scale = opts.scale ?? 1;
  const maxX = Math.ceil(Math.max(opts.minWidth ?? 400, ...view.nodes.map((n) => n.x + n.width + 200)));
  const maxY = Math.ceil(Math.max(opts.minHeight ?? 300, ...view.nodes.map((n) => n.y + n.height + 200)));
  const svg = el("svg", { width: fmt(maxX * scale), height: fmt(maxY * scale), viewBox: `0 0 ${maxX} ${maxY}` });
  if (scale !== 1) svg.style.setProperty("--zoom", String(scale));
  if (opts.grid) svg.appendChild(gridLayer(opts.grid, maxX, maxY, scale));

  const nodes = [...view.nodes].sort((a, b) => a.depth - b.depth);
  const hasChildren = new Set(nodes.map((n) => n.parent_id).filter((p): p is string => p !== null));
  for (const n of nodes) {
    svg.appendChild(drawNode(n, hasChildren.has(n.id), opts.imageUrl));
  }

  // Archi paints all connections after all objects.
  for (const c of view.connections) {
    drawConnection(svg, c, c.relationship_id !== null && invalid.has(c.relationship_id), selected.has(c.id));
  }

  // GEF SnapFeedbackPolicy: a blue line across the view at each guide the figure snapped to.
  for (const g of opts.guides ?? []) {
    const at = fmt(g.at + 0.5);
    svg.appendChild(el("line", g.vertical ? { class: "guide", x1: at, y1: 0, x2: at, y2: maxY } : { class: "guide", x1: 0, y1: at, x2: maxX, y2: at }));
  }

  // Equal-spacing markers (draw.io/Figma style): a line with end ticks and the distance.
  for (const g of opts.gaps ?? []) {
    const t = 4 / scale;
    const [a, b, c] = [fmt(g.from), fmt(g.to), fmt(g.at)];
    const d = g.horizontal
      ? `M${a},${c} H${b} M${a},${fmt(g.at - t)} V${fmt(g.at + t)} M${b},${fmt(g.at - t)} V${fmt(g.at + t)}`
      : `M${c},${a} V${b} M${fmt(g.at - t)},${a} H${fmt(g.at + t)} M${fmt(g.at - t)},${b} H${fmt(g.at + t)}`;
    const marker = el("g", { class: "gap" });
    marker.appendChild(el("path", { d }));
    const mid = (g.from + g.to) / 2;
    const label = el("text", g.horizontal ? { x: fmt(mid), y: fmt(g.at - 6 / scale) } : { x: fmt(g.at + 6 / scale), y: fmt(mid + 4 / scale) });
    label.textContent = String(Math.round(g.to - g.from));
    label.setAttribute("text-anchor", g.horizontal ? "middle" : "start");
    label.setAttribute("font-size", fmt(11 / scale));
    marker.appendChild(label);
    svg.appendChild(marker);
  }

  const source = nodes.find((n) => n.id === opts.connectSource);
  if (source) {
    const o = 2 / scale;
    svg.appendChild(
      el("rect", {
        class: "connect-outline",
        x: fmt(source.x - o),
        y: fmt(source.y - o),
        width: fmt(source.width + 2 * o),
        height: fmt(source.height + 2 * o),
      }),
    );
  }
  // A connection as the source of a new one (association from a relationship): outline the line.
  const sourceLine = view.connections.find((c) => c.id === opts.connectSource);
  if (sourceLine) svg.appendChild(el("polyline", { class: "connect-outline", points: sourceLine.points.map((q) => q.join(",")).join(" ") }));

  // Selection outlines on top. The last selected figure is GEF's primary selection (reference for
  // align and match size): solid outline. Resize handles when exactly one object is selected.
  const sel = nodes.filter((n) => selected.has(n.id));
  const primary = [...selected].filter((id) => sel.some((n) => n.id === id)).pop();
  for (const n of sel) {
    const o = 2 / scale;
    const cls = n.id === primary && sel.length > 1 ? "selection primary" : "selection";
    svg.appendChild(el("rect", { class: cls, x: fmt(n.x - o), y: fmt(n.y - o), width: fmt(n.width + 2 * o), height: fmt(n.height + 2 * o), "data-id": n.id }));
  }
  if (sel.length === 1) {
    // GEF ResizableEditPolicy: four corners and four edge midpoints; `data-dir` = the dragged edges.
    const n = sel[0];
    const h = HANDLE / scale;
    const xs = { w: n.x, c: n.x + n.width / 2, e: n.x + n.width };
    const ys = { n: n.y, m: n.y + n.height / 2, s: n.y + n.height };
    const handles: [string, number, number][] = [
      ["nw", xs.w, ys.n],
      ["n", xs.c, ys.n],
      ["ne", xs.e, ys.n],
      ["e", xs.e, ys.m],
      ["se", xs.e, ys.s],
      ["s", xs.c, ys.s],
      ["sw", xs.w, ys.s],
      ["w", xs.w, ys.m],
    ];
    for (const [dir, x, y] of handles) {
      svg.appendChild(
        el("rect", { class: "handle", x: fmt(x - h / 2), y: fmt(y - h / 2), width: fmt(h), height: fmt(h), "data-handle": n.id, "data-dir": dir }),
      );
    }
  }

  // Bendpoint handles on a single selected connection (GEF ManualBendpointEditPolicy): squares on
  // the bendpoints (drag = move), small circles on segment midpoints (drag = new bendpoint there).
  const selConns = view.connections.filter((c) => selected.has(c.id));
  if (selConns.length === 1 && selected.size === 1) {
    const c = selConns[0];
    const pts = c.points;
    // A straight connection that Archi's FanRouter bent has a drawn middle point that is not a
    // stored bendpoint: offer only "new bendpoint" there.
    const fanned = pts.length - 2 !== c.bendpoints;
    if (fanned) {
      svg.appendChild(el("circle", { class: "bend-new", cx: fmt(pts[1][0]), cy: fmt(pts[1][1]), r: fmt(3.5 / scale), "data-bend-new": c.id, "data-index": 0 }));
    }
    for (let i = 0; !fanned && i + 1 < pts.length; i++) {
      const [x1, y1] = pts[i];
      const [x2, y2] = pts[i + 1];
      if (Math.hypot(x2 - x1, y2 - y1) * scale < 16) continue;
      svg.appendChild(
        el("circle", { class: "bend-new", cx: fmt((x1 + x2) / 2), cy: fmt((y1 + y2) / 2), r: fmt(3.5 / scale), "data-bend-new": c.id, "data-index": i }),
      );
    }
    for (let i = 1; !fanned && i < pts.length - 1; i++) {
      svg.appendChild(
        el("rect", {
          class: "bend",
          x: fmt(pts[i][0] - 3.5 / scale),
          y: fmt(pts[i][1] - 3.5 / scale),
          width: fmt(7 / scale),
          height: fmt(7 / scale),
          "data-bend": c.id,
          "data-index": i - 1,
        }),
      );
    }
    // End handles: drag onto another object to reconnect.
    for (const [end, p] of [
      ["source", pts[0]],
      ["target", pts[pts.length - 1]],
    ] as const) {
      svg.appendChild(el("circle", { class: "conn-end", cx: fmt(p[0]), cy: fmt(p[1]), r: fmt(5 / scale), "data-end": end, "data-conn": c.id }));
    }
  }
  return svg;
}
