// SVG rendering of a RenderView produced by the Rust core, following Archi's figures
// (knowledge/archi-internals/rendering.md). Element shapes and icons live in ./notation.

import type { RenderConnection } from "./generated/RenderConnection";
import type { RenderNode } from "./generated/RenderNode";
import type { RenderView } from "./generated/RenderView";
import { drawnLines, lineStyle, type Pt } from "./line-path";
import { t } from "./i18n";
import { cssFont, fontPx, isDefaultFont, lineHeight, parseFont, type FontSpec } from "./font";
import { legendRows } from "./legend";
import { darker, defaultFill, figureFor, type Box, type Colors } from "./notation";
import { imageBox } from "./notation/image";
import { group, junction, lineColour, note, viewReference } from "./notation/diagram";
import { fmt, inner } from "./notation/shapes";

// Render data from the core (view.rs), types generated from the Rust ones (backlog 51).
export type { RenderConnection, RenderNode, RenderView };

export interface RenderOptions {
  /** Relationship ids that break Archi's rules (drawn red). */
  invalid?: Set<string>;
  /** Selected diagram object / connection ids. */
  selected?: Set<string>;
  /**
   * The figures of the last drawing by their data: figures that did not change (a selection, a
   * marquee) move into this drawing instead of being made again. Only for a drawing that replaces
   * the last one.
   */
  figures?: WeakMap<RenderNode, SVGElement>;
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
  /**
   * Put before the ids inside the drawing (clip paths, gradients). They come from the figures' ids:
   * without it two drawings of one view in the page share them, and one is clipped as the other.
   */
  ids?: string;
  /** The view routes with Archi's Manhattan router: no bendpoint handles (Archi removes that policy). */
  noBendpoints?: boolean;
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
function textWidth(s: string, font?: FontSpec): number {
  measureCtx ??= document.createElement("canvas").getContext("2d");
  if (!measureCtx) return s.length * 6.5 * (font ? fontPx(font) / 12 : 1);
  measureCtx.font = font ? cssFont(font) : FONT;
  return measureCtx.measureText(s).width;
}

/** Soft word wrap like Draw2d's TextFlow: break at spaces, split words that don't fit. */
function wrap(text: string, width: number, font?: FontSpec): string[] {
  const lines: string[] = [];
  for (const para of text.split(/\r?\n/)) {
    let line = "";
    for (const word of para.split(/\s+/).filter(Boolean)) {
      const candidate = line ? `${line} ${word}` : word;
      if (textWidth(candidate, font) <= width || !line) {
        line = candidate;
      } else {
        lines.push(line);
        line = word;
      }
      // A single word wider than the box is broken by characters ("Representatio" / "n").
      while (textWidth(line, font) > width && line.length > 1) {
        let cut = line.length - 1;
        while (cut > 1 && textWidth(line.slice(0, cut), font) > width) cut--;
        lines.push(line.slice(0, cut));
        line = line.slice(cut);
      }
    }
    lines.push(line);
  }
  return lines;
}

/** A text element in a font other than the default (inline style: the stylesheet sets the default). */
function styleFont(t: SVGTextElement, font: FontSpec | undefined) {
  if (font && !isDefaultFont(font)) t.style.font = cssFont(font);
}

function drawText(g: SVGGElement, text: string, area: Box, align: number, position: number, color: string, font?: FontSpec) {
  if (!text) return;
  const box = { x: area.x + TEXT_MARGIN, y: area.y + TEXT_MARGIN, width: area.width - 2 * TEXT_MARGIN, height: area.height - 2 * TEXT_MARGIN };
  const lines = wrap(text, Math.max(box.width, 1), font);
  const lh = font ? lineHeight(font) : LINE_HEIGHT;
  const baseline = Math.round((lh * 3) / 4);
  const total = lines.length * lh;
  const top = position === POS_TOP ? box.y : position === POS_CENTRE ? box.y + (box.height - total) / 2 : box.y + box.height - total;
  const anchor = align === ALIGN_LEFT ? "start" : align === ALIGN_RIGHT ? "end" : "middle";
  const x = align === ALIGN_LEFT ? box.x : align === ALIGN_RIGHT ? box.x + box.width : box.x + box.width / 2;
  lines.forEach((line, i) => {
    const t = el("text", { x: fmt(x), y: fmt(top + i * lh + baseline), "text-anchor": anchor, fill: color });
    styleFont(t, font);
    t.textContent = line;
    g.appendChild(t);
  });
  // data-text: where the text is, "x y width height" in model units (Archi's text control: a click
  // on it edits the name, story 94).
  const w = Math.min(Math.max(...lines.map((l) => textWidth(l, font))), box.width);
  const left = align === ALIGN_LEFT ? x : align === ALIGN_RIGHT ? x - w : x - w / 2;
  g.setAttribute("data-text", [left, top, w, total].map(fmt).join(" "));
}

// ── appearance (Archi's Appearance tab, backlog 90e; knowledge/archi-internals/rendering.md §3) ──

// Figures are drawn with these stand-in colours, then every part painted in them gets the real
// colour and the figure's opacity, gradient, line width and line style: the notation code stays
// free of appearance settings.
const PAINT_FILL = "#fe0001";
const PAINT_DARKER = "#fe0002";
const PAINT_LINE = "#fe0003";

/** `AbstractDiagramModelObjectFigure#setLineStyle`: dashed [8, 4], dotted [2, 4]. */
const LINE_DASH: Record<number, string> = { 1: "8 4", 2: "2 4" };

/**
 * Paint a figure drawn with the stand-in colours: fill and darker faces with the fill alpha (and
 * the gradient on the fill), outlines with the line colour, line alpha, width and style.
 * Viewpoint-ghosted figures: fill alpha min(100, alpha), line alpha 100.
 */
function paint(g: SVGGElement, n: RenderNode, c: Colors, box: Box) {
  const alpha = n.ghost ? Math.min(100, n.alpha) : n.alpha;
  const lineAlpha = n.ghost ? 100 : n.line_alpha;
  let fill = c.fill;
  if (n.gradient >= 0 && n.gradient <= 3) {
    // FigureUtils.createGradient: fill colour to white, the far end 15 % beyond the figure.
    const { x, y, width: w, height: h } = box;
    const r = x + w;
    const b = y + h;
    const dw = Math.trunc(w * 0.15);
    const dh = Math.trunc(h * 0.15);
    const [x1, y1, x2, y2] = [
      [x, y, x, b + dh],
      [x, y, r + dw, y],
      [r, y, x - dw, y],
      [x, b, x, y - dh],
    ][n.gradient];
    const id = `gradient-${n.id}`;
    const grad = el("linearGradient", { id, gradientUnits: "userSpaceOnUse", x1, y1, x2, y2 });
    grad.append(el("stop", { offset: 0, "stop-color": c.fill }), el("stop", { offset: 1, "stop-color": "#ffffff" }));
    g.appendChild(el("defs", {})).appendChild(grad);
    fill = `url(#${id})`;
  }
  for (const part of g.querySelectorAll<SVGElement>("[fill], [stroke]")) {
    const f = part.getAttribute("fill");
    const s = part.getAttribute("stroke");
    if (f === PAINT_FILL || f === PAINT_DARKER) {
      part.setAttribute("fill", f === PAINT_FILL ? fill : c.darker);
      if (alpha < 255) part.setAttribute("fill-opacity", fmt(alpha / 255));
    } else if (f === PAINT_LINE) {
      part.setAttribute("fill", c.line);
    }
    if (s === PAINT_FILL || s === PAINT_DARKER) part.setAttribute("stroke", s === PAINT_FILL ? c.fill : c.darker);
    if (s === PAINT_LINE) {
      if (n.line_style === 3) {
        part.setAttribute("stroke", "none");
        continue;
      }
      part.setAttribute("stroke", c.line);
      if (n.line_width > 1) part.setAttribute("stroke-width", String(n.line_width));
      if (lineAlpha < 255) part.setAttribute("stroke-opacity", fmt(lineAlpha / 255));
      if (LINE_DASH[n.line_style]) part.setAttribute("stroke-dasharray", LINE_DASH[n.line_style]);
    }
    // The type icon of a ghosted figure is drawn at alpha 100 too.
    const painted = [f, s].some((v) => v === PAINT_FILL || v === PAINT_DARKER || v === PAINT_LINE);
    if (n.ghost && !painted) {
      part.setAttribute("fill-opacity", GHOST_ALPHA);
      part.setAttribute("stroke-opacity", GHOST_ALPHA);
    }
  }
}

/** The box the outline is drawn in: a wider line stays inside the figure (`applyLineWidthOffset`). */
function outlineBox(n: RenderNode): Box {
  const inset = n.line_width > 1 && n.line_style !== 3 ? (n.line_width - 1) / 2 : 0;
  return { x: n.x + inset, y: n.y + inset, width: n.width - 2 * inset, height: n.height - 2 * inset };
}

// ── non-ArchiMate figures ──

/** Group tab height: max(18, font height) (`GroupFigure`). */
function groupTab(font: FontSpec): number {
  return Math.max(18, lineHeight(font));
}

/**
 * Archi's iconic image, clipped to the figure, and the outline of `body` over it (Archi draws the
 * fill, the image, then the outline).
 */
function drawImage(g: SVGGElement, n: RenderNode, url: string, body: SVGElement, tab?: number) {
  // Taken first: a group or note is drawn into `g` itself.
  const shapes = [...body.childNodes].map((c) => c.cloneNode(true));
  const clipId = `clip-${n.id}`;
  const clip = el("clipPath", { id: clipId });
  clip.appendChild(el("rect", { x: n.x, y: n.y, width: n.width, height: n.height }));
  const box = el("g", { class: "figure-image", "clip-path": `url(#${clipId})` });
  const at = imageBox(n, n.image_size ?? [32, 32], tab);
  // A line of 3 px is drawn half its width further in, and the image with it.
  const shift = n.line_width === 3 ? 1.5 : 0;
  box.appendChild(el("image", { href: url, x: fmt(at.x + shift), y: fmt(at.y + shift), width: at.width, height: at.height }));
  g.append(clip, box);
  const outline = el("g", {});
  outline.append(...shapes);
  outline.querySelectorAll("defs").forEach((e) => e.remove());
  for (const part of outline.querySelectorAll<SVGElement>("[fill]")) part.setAttribute("fill", "none");
  g.appendChild(outline);
}

/** A legend: a rectangle with the rows on top, clipped to the bounds (`LegendFigure`). */
function drawLegend(
  g: SVGGElement,
  n: RenderNode,
  colors: Colors,
  stand: Colors,
  fontColor: string,
  font: FontSpec,
  imageUrl?: (path: string) => string | undefined,
) {
  const outline = outlineBox(n);
  g.classList.add("legend");
  g.appendChild(markup(note(n, outline, stand, 1)));
  paint(g, n, colors, outline);
  const { icons, texts } = legendRows(n, n.legend!, (s) => textWidth(s, font), lineHeight(font), imageUrl);
  const clipId = `clip-${n.id}`;
  const clip = el("clipPath", { id: clipId });
  clip.appendChild(el("rect", { x: n.x, y: n.y, width: n.width, height: n.height }));
  const rows = markup(icons);
  rows.setAttribute("clip-path", `url(#${clipId})`);
  for (const row of texts) {
    const text = el("text", { x: fmt(row.x), y: fmt(row.y), fill: fontColor });
    styleFont(text, font);
    text.textContent = row.text;
    rows.appendChild(text);
  }
  g.append(clip, rows);
}

/** The size a legend's rows need: Archi's Default Size (`LegendGraphics#getDefaultSize`); 210 × 320 without rows. */
export function legendSize(n: RenderNode): { width: number; height: number } {
  if (!n.legend?.entries.length) return { width: 210, height: 320 };
  const font = parseFont(n.font);
  const { width, height } = legendRows(n, n.legend, (s) => textWidth(s, font), lineHeight(font));
  return { width: Math.round(width), height: Math.round(height) };
}

function drawNode(n: RenderNode, hasChildren: boolean, imageUrl?: (path: string) => string | undefined): SVGGElement {
  // data-bounds: absolute model geometry "x y width height", for tests.
  const g = el("g", { class: "node", "data-id": n.id, "data-name": n.name, "data-bounds": `${n.x} ${n.y} ${n.width} ${n.height}` });
  const fill = n.fill_color ?? defaultFill(n.element_kind, n.kind);
  const colors: Colors = { fill, line: lineColour(n, fill), darker: darker(fill), icon: n.ghost ? GHOST_ICON : (n.icon_color ?? "#000000") };
  const stand: Colors = { fill: PAINT_FILL, line: PAINT_LINE, darker: PAINT_DARKER, icon: colors.icon };
  const fontColor = n.ghost ? GHOST_TEXT : (n.font_color ?? "#000000");
  const font = parseFont(n.font);
  const outline = outlineBox(n);
  if (n.ghost) g.classList.add("ghost");

  if (n.element_kind === "Junction") {
    g.appendChild(markup(junction(n, colors, n.junction_type === "or", n.line_width, n.alpha, n.line_alpha)));
    return g;
  }
  const url = n.image ? imageUrl?.(n.image) : undefined;
  if (n.kind === "Group") {
    g.appendChild(markup(group(outline, stand, n.border_type, textWidth(n.label, font), groupTab(font))));
    paint(g, n, colors, n);
    if (url) drawImage(g, n, url, g, groupTab(font));
    drawText(g, n.label, { x: n.x, y: n.y - 1, width: n.width, height: groupTab(font) }, n.text_alignment ?? ALIGN_LEFT, POS_TOP, fontColor, font);
    return g;
  }
  if (n.kind === "DiagramModelImage") {
    // DiagramImageFigure: the picture stretched to the bounds at the fill alpha; an outline only
    // with a border colour.
    if (url) {
      const img = el("image", { href: url, x: n.x, y: n.y, width: n.width, height: n.height, preserveAspectRatio: "none" });
      if (n.alpha < 255) img.setAttribute("opacity", fmt(n.alpha / 255));
      g.appendChild(img);
    } else
      g.appendChild(
        el("rect", { x: n.x + 0.5, y: n.y + 0.5, width: n.width - 1, height: n.height - 1, fill: "#ffffff", stroke: "#c0c0c0", "stroke-dasharray": "4 3" }),
      );
    if (n.border_color) {
      const r = inner(outline);
      const border = el("rect", { x: fmt(r.x), y: fmt(r.y), width: fmt(r.width), height: fmt(r.height), fill: "none", stroke: PAINT_LINE });
      const frame = el("g", {});
      frame.appendChild(border);
      paint(frame, n, { ...colors, line: n.border_color }, n);
      g.appendChild(frame);
    }
    return g;
  }
  if (n.legend) {
    drawLegend(g, n, colors, stand, fontColor, font, imageUrl);
    return g;
  }
  if (n.kind === "Note") {
    g.appendChild(markup(note(n, outline, stand, n.border_type)));
    // NoteFigure paints the gradient on the dog ear only.
    paint(g, n.border_type === 0 ? n : { ...n, gradient: -1 }, colors, n);
    if (url) drawImage(g, n, url, g);
    drawText(g, n.label, n, n.text_alignment ?? ALIGN_LEFT, n.text_position ?? POS_TOP, fontColor, font);
    return g;
  }

  const fig = n.view_id ? viewReference(n) : figureFor(n.element_kind ?? "");
  const type1 = n.figure_type === 1 && fig.body1 !== undefined;
  // The body in the outline box (a wide line stays inside the figure), the icon at Archi's origin.
  const body = markup(type1 ? fig.body1!({ ...n, ...outline }, stand) : fig.body0({ ...n, ...outline }, stand));
  paint(body, n, colors, outline);
  g.appendChild(body);
  if (url) drawImage(g, n, url, body);
  // `isIconVisible`: by default an image replaces the corner icon.
  const iconVisible = n.icon_visible === 1 || (n.icon_visible === 0 && !url);
  if (!type1 && fig.icon && iconVisible) {
    const icon = markup(fig.icon(n, stand));
    paint(icon, { ...n, gradient: -1 }, colors, outline);
    g.appendChild(icon);
  }

  const leftByDefault = n.element_kind === "Grouping";
  const align = n.text_alignment ?? (leftByDefault ? ALIGN_LEFT : ALIGN_CENTER);
  const position = n.text_position ?? POS_TOP;
  let area: Box = { x: n.x, y: n.y, width: n.width, height: n.height };
  if (type1) {
    area = fig.text1?.(area) ?? area;
  } else if (fig.icon && iconVisible && position === POS_TOP) {
    // calculateTextControlBounds: keep text clear of the corner icon, except on the left (Archi draws over it).
    const inset = (fig.iconOffset ?? 20) - 4;
    if (align === ALIGN_CENTER) area = { ...area, x: area.x + inset, width: area.width - 2 * inset };
    else if (align === ALIGN_RIGHT) area = { ...area, width: area.width - inset };
  }
  // A container's label stays at the top; that is Archi's default anyway (TOP).
  void hasChildren;
  drawText(g, n.label, area, align, position, fontColor, font);
  return g;
}

// ── connections ──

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

const OPEN_ARROW: Pt[] = [
  [-1, 1],
  [0, 0],
  [-1, -1],
];

const filled = (scale: Pt) => (tip: Pt, ref: Pt, color: string) => polygon(decoration(tip, ref, ARROW, scale), color, color);
const open = (scale: Pt) => (tip: Pt, ref: Pt, color: string) => polyline(decoration(tip, ref, OPEN_ARROW, scale), color);
const filledArrow = filled([7, 3]);
const openArrow = open([7, 3]);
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

/** A plain connection's `type` flags (IDiagramModelConnection), in the order Archi's LineConnectionFigure checks them. */
function plainStyle(type: number): ConnStyle {
  const head = (fill: number, line: number, hollow: number) =>
    type & fill ? filled([10, 6]) : type & line ? open([8, 5]) : type & hollow ? hollowTriangle : undefined;
  return { dash: type & 2 ? "4 4" : type & 4 ? "1 4" : undefined, source: head(8, 128, 32), target: head(1, 64, 16) };
}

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
      return plainStyle(c.line_type);
  }
}

/** The box of a connection's label from its position (Archi's label locators, worked out in the core). */
export function labelBox({ label_spot: at }: RenderConnection, width: number, height: number): Box {
  return { x: at.x - (width * (1 - at.h)) / 2, y: at.y - (height * (1 - at.v)) / 2, width, height };
}

/** `drawn` = the points of the line with its curves and jumps; everything else sits on the routed points. */
function drawConnection(svg: SVGSVGElement, c: RenderConnection, drawn: Pt[], invalid: boolean, selected: boolean) {
  const color = invalid ? "#dc2626" : selected ? "#2563eb" : c.ghost ? GHOST_TEXT : (c.line_color ?? "#000000");
  const style = connectionStyle(c);
  const pts = c.points as Pt[];
  const list = (line: Pt[]) => line.map((p) => p.map(fmt).join(",")).join(" ");
  const g = el("g", { class: ["conn", invalid ? "invalid" : "", selected ? "selected" : "", c.ghost ? "ghost" : ""].filter(Boolean).join(" ") });
  // Line width 1..3 (Archi's Normal, Medium, Heavy); a selected or invalid line one wider.
  const width = Math.max(1, c.line_width) + (invalid || selected ? 1 : 0);
  const line = el("polyline", { points: list(drawn), fill: "none", stroke: color, "stroke-width": width });
  if (style.dash) line.setAttribute("stroke-dasharray", style.dash);
  g.appendChild(line);
  let deco = "";
  if (style.source && pts.length > 1) deco += style.source(pts[0], pts[1], color);
  if (style.target && pts.length > 1) deco += style.target(pts[pts.length - 1], pts[pts.length - 2], color);
  if (deco) g.appendChild(markup(deco));
  svg.appendChild(g);

  // Wide transparent twin for easier clicking.
  const hit = el("polyline", { class: "conn-hit", points: list(pts), "data-id": c.id });
  const title = el("title", {});
  title.textContent = (invalid ? t("Invalid: ") : "") + (c.relationship_kind ?? c.kind).replace(/Relationship$/, "") + (c.name ? ` "${c.name}"` : "");
  hit.appendChild(title);
  svg.appendChild(hit);

  // The label as the core composed it, at the source, the middle or the target.
  if (c.label) {
    const font = parseFont(c.font);
    const lh = lineHeight(font);
    const lines = c.label.split(/\r?\n/);
    const at = labelBox(c, Math.max(...lines.map((l) => textWidth(l, font))), lh * lines.length);
    // CLIPPED label strategy: the line is cut where the label sits, 1 px wider on both sides.
    const box = { x: fmt(at.x - 1), y: fmt(at.y), width: fmt(at.width + 2), height: at.height };
    g.appendChild(el("rect", { ...box, fill: "#ffffff", class: "label-bg" }));
    // The label is a click area too, as in Archi: it selects the connection, or edits its name (story 94).
    svg.appendChild(el("rect", { ...box, class: "conn-label", "data-id": c.id, "data-text": `${box.x} ${box.y} ${box.width} ${box.height}` }));
    const [x, anchor] =
      c.text_alignment === ALIGN_LEFT ? [at.x, "start"] : c.text_alignment === ALIGN_RIGHT ? [at.x + at.width, "end"] : [at.x + at.width / 2, "middle"];
    lines.forEach((line, i) => {
      const text = el("text", { x: fmt(x), y: fmt(at.y + lh * (i + 0.75)), "text-anchor": anchor, fill: c.ghost ? GHOST_TEXT : (c.font_color ?? "#000000") });
      styleFont(text, font);
      text.textContent = line;
      g.appendChild(text);
    });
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
    const figure = opts.figures?.get(n) ?? drawNode(n, hasChildren.has(n.id), opts.imageUrl);
    opts.figures?.set(n, figure);
    svg.appendChild(figure);
  }

  // Archi paints all connections after all objects.
  // The Visualiser's lines are straight, as Archi's (its edges are no diagram connections).
  const routed = view.connections.map((c) => c.points as Pt[]);
  const drawn = view.id === "visualiser" ? routed : drawnLines(routed, lineStyle);
  view.connections.forEach((c, i) => {
    drawConnection(svg, c, drawn[i], c.relationship_id !== null && invalid.has(c.relationship_id), selected.has(c.id));
  });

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
  // A junction is not resizable (Archi's LeafEditPart installs a NonResizableEditPolicy): no handles.
  if (sel.length === 1 && sel[0].element_kind !== "Junction") {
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
    const fanned = pts.length - 2 !== c.bendpoints || !!opts.noBendpoints;
    if (fanned && !opts.noBendpoints) {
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
  if (opts.ids) ownIds(svg, opts.ids);
  return svg;
}

/** See `RenderOptions.ids`. */
function ownIds(svg: SVGSVGElement, prefix: string) {
  for (const e of svg.querySelectorAll("[id]")) e.id = prefix + e.id;
  for (const name of ["fill", "clip-path"]) {
    for (const e of svg.querySelectorAll(`[${name}^="url(#"]`)) e.setAttribute(name, e.getAttribute(name)!.replace("url(#", `url(#${prefix}`));
  }
}
