// Archi 5.10's legend (backlog 100; knowledge/archi-internals/legend.md): a rectangle listing the
// concept types and specializations used on the view, each with its icon. The rows come from the
// core (crates/archimate-core/src/legend.rs); the drawing follows LegendFigure and
// LegendGraphics#drawLegend (com.archimatetool.editor/diagram/figures/diagram/).

import type { LegendEntry } from "./generated/LegendEntry";
import type { RenderLegend } from "./generated/RenderLegend";
import { defaultFill, figureFor } from "./notation";
import { fmt } from "./notation/shapes";
import type { Box } from "./notation/types";

const LEFT_MARGIN = 5;
const ICON_MARGIN = 26;
const VERTICAL_START = 5;
const VERTICAL_SPACING = 22;

/**
 * `getIconOrigin()` of each element figure (`FIG/elements/*Figure.java`) as (right − dx, top + dy):
 * Beam's corner icons are drawn there, so an icon is moved from there to the legend's origin.
 */
const ORIGIN: Record<string, [number, number]> = {};
const at = (dx: number, dy: number, ...kinds: string[]) => kinds.forEach((k) => (ORIGIN[k] = [dx, dy]));
at(20, 7, "BusinessService", "ApplicationService", "TechnologyService", "Resource");
at(18, 10, "BusinessProcess", "ApplicationProcess", "TechnologyProcess");
at(16, 19, "BusinessFunction", "ApplicationFunction", "TechnologyFunction");
at(12, 5, "BusinessInteraction", "ApplicationInteraction", "TechnologyInteraction");
at(20, 6, "BusinessEvent", "ApplicationEvent", "TechnologyEvent", "ImplementationEvent", "Driver", "Principle");
at(14, 6, "BusinessInterface", "ApplicationInterface", "TechnologyInterface");
at(18, 7, "BusinessCollaboration", "ApplicationCollaboration", "TechnologyCollaboration", "BusinessRole");
at(17, 6, "BusinessObject", "DataObject", "Contract", "Product", "Grouping", "WorkPackage");
at(14, 19, "ApplicationComponent");
at(16, 6, "Artifact");
at(18, 8, "Node");
at(16, 5, "Device");
at(17, 7, "SystemSoftware");
at(18, 14, "CommunicationNetwork");
at(20, 10, "Path");
at(19, 17, "Equipment", "Facility");
at(20, 12, "DistributionNetwork");
at(12, 12, "Material");
at(11, 4, "BusinessActor");
at(18, 6, "Representation", "Deliverable", "Gap");
at(9, 20, "Location");
at(20, 9, "Stakeholder");
at(15, 6, "Assessment");
at(19, 6, "Goal");
at(24, 9, "Outcome");
at(19, 8, "Requirement", "Constraint");
at(17, 8, "Meaning");
at(19, 7, "Value", "ValueStream");
at(17, 5, "Capability");
at(17, 4, "CourseOfAction");
at(20, 13, "Plateau");

/** `LegendGraphics#drawIcon`: where each type's icon starts, from the row's icon x and mid y. */
const LEGEND_ORIGIN: Record<string, [number, number]> = {};
const lo = (dx: number, dy: number, ...kinds: string[]) => kinds.forEach((k) => (LEGEND_ORIGIN[k] = [dx, dy]));
lo(7, 7, "ApplicationComponent");
lo(6, -8, "Artifact");
lo(9, -6, "Assessment");
lo(8, -8, "BusinessActor");
lo(5, -5, "BusinessCollaboration", "ApplicationCollaboration", "TechnologyCollaboration");
lo(4, -5, "BusinessEvent", "ApplicationEvent", "TechnologyEvent", "ImplementationEvent");
lo(6, 6, "BusinessFunction", "ApplicationFunction", "TechnologyFunction");
lo(11, -6, "BusinessInteraction", "ApplicationInteraction", "TechnologyInteraction");
lo(10, -5, "BusinessInterface", "ApplicationInterface", "TechnologyInterface");
lo(5, -5, "BusinessObject", "DataObject");
lo(5, -2, "BusinessProcess", "ApplicationProcess", "TechnologyProcess");
lo(4, -4, "BusinessRole");
lo(4, -5, "BusinessService", "ApplicationService", "TechnologyService");
lo(5, -6, "Capability");
lo(4, 1, "CommunicationNetwork");
lo(8, -5, "Constraint");
lo(5, -5, "Contract");
lo(10, -7, "CourseOfAction");
lo(5, -5, "Deliverable");
lo(6, -6, "Device");
lo(5, 0, "DistributionNetwork");
lo(5, -6, "Driver");
lo(6, 1, "Equipment");
lo(5, 5, "Facility");
lo(5, -6, "Gap", "Goal", "Grouping", "Outcome");
lo(4, -8, "Junction");
lo(11, 7, "Location");
lo(11, 0, "Material");
lo(6, -4, "Meaning");
lo(5, -4, "Node", "Stakeholder");
lo(5, 0, "Path");
lo(4, 3, "Plateau");
lo(5, -7, "Principle");
lo(5, -5, "Product", "Representation", "SystemSoftware", "WorkPackage");
lo(8, -5, "Requirement");
lo(4, -5, "Resource", "Value", "ValueStream");

/**
 * Areas Archi fills that the icon's own strokes do not enclose, on the 120 × 55 box of `icon()`
 * (each delegate's `backgroundColor != null` branches).
 */
const EVENT = "M100.5,6.5 H112.5 A4,4.5 0 0 1 112.5,15.5 H100.5 A4,4.5 0 0 0 100.5,6.5 Z";
const UNDERLAY: Record<string, string> = {
  BusinessEvent: EVENT,
  ApplicationEvent: EVENT,
  TechnologyEvent: EVENT,
  ImplementationEvent: EVENT,
  BusinessRole: "M104.5,7.5 H114.5 V15.5 H104.5 Z",
  Stakeholder: "M104.5,9.5 H111.5 V16.5 H104.5 Z",
  Meaning: "M104,9.5 H113.5 V15.5 H104 Z",
  DistributionNetwork: "M101.5,10.5 H114.5 L116.5,12.5 L114.5,14.5 H101.5 L99.5,12.5 Z",
};
/** Icons whose own paths stay unfilled: lines and arrowheads, or filled by the underlay. */
const LINES_ONLY = new Set([
  "Path",
  "Plateau",
  "WorkPackage",
  "DistributionNetwork",
  "BusinessEvent",
  "ApplicationEvent",
  "TechnologyEvent",
  "ImplementationEvent",
]);

/** An icon with the background colour behind it, as Archi's icon delegates fill it when one is given. */
function withBackground(kind: string, svg: string, fill: string): string {
  const under = UNDERLAY[kind] ? `<path d="${UNDERLAY[kind]}" fill="${fill}"/>` : "";
  if (LINES_ONLY.has(kind)) return under + svg;
  // Archi fills a cog's outline, the hub included: each closed ring on its own.
  if (kind === "Equipment") return `<path d="${(svg.match(/M[^MZ]*Z/g) ?? []).join(" ")}" fill="${fill}"/>` + svg;
  // The driver's wheel is one path with holes.
  const rule = kind === "Driver" ? ' fill-rule="evenodd"' : "";
  // A 2 px stroke is a thick line (the arrow of Course of Action), not an outline.
  return (
    under + svg.replace(/<[^>]*fill="none"[^>]*>/g, (tag) => (tag.includes('stroke-width="2"') ? tag : tag.replace('fill="none"', `fill="${fill}"${rule}`)))
  );
}

const line = (d: string, extra = "") => `<path d="${d}" fill="none" stroke="#000000" stroke-width="1"${extra}/>`;
const closed = (d: string, fill: string) => `<path d="${d}" fill="${fill}" stroke="#000000" stroke-width="1"/>`;
/** Archi's pixel coordinates with GDI+'s half-pixel stroke offset. */
const p = (x: number, y: number) => `${fmt(x + 0.5)},${fmt(y + 0.5)}`;

/** The 13 × 13 relationship glyphs (`FIG/connections/*ConnectionFigure#getIconDelegate`) at `(x, y)`. */
function relationIcon(kind: string, x: number, y: number): string {
  const diag = `M${p(x, y + 13)} L${p(x + 13, y)}`;
  const arrow = `M${p(x + 8, y)} L${p(x + 13, y)} L${p(x + 13, y + 5)}`;
  const triangle = `M${p(x + 7, y)} L${p(x + 13, y)} L${p(x + 13, y + 6)} Z`;
  const dashed = (d: string, dash: string) => line(d, ` stroke-dasharray="${dash}"`);
  switch (kind) {
    case "CompositionRelationship":
      return (
        `<rect x="${fmt(x + 0.5)}" y="${fmt(y + 9.5)}" width="4" height="4" fill="#000000" stroke="#000000"/>` + line(`M${p(x + 4, y + 9)} L${p(x + 13, y)}`)
      );
    case "AggregationRelationship":
      return `<rect x="${fmt(x + 0.5)}" y="${fmt(y + 9.5)}" width="4" height="4" fill="none" stroke="#000000"/>` + line(`M${p(x + 4, y + 9)} L${p(x + 13, y)}`);
    case "AssignmentRelationship":
      return line(diag) + closed(`${arrow} Z`, "#000000") + `<circle cx="${fmt(x + 1.5)}" cy="${fmt(y + 11.5)}" r="2.5" fill="#000000"/>`;
    case "RealizationRelationship":
      return dashed(`M${p(x, y + 13)} L${p(x + 10, y + 3)}`, "1.5") + closed(triangle, "none");
    case "SpecializationRelationship":
      return line(`M${p(x, y + 13)} L${p(x + 10, y + 3)}`) + closed(triangle, "none");
    case "ServingRelationship":
      return line(`${diag} ${arrow}`);
    case "AccessRelationship":
      return dashed(diag, "1.5") + line(arrow);
    case "InfluenceRelationship":
      return dashed(diag, "3 1.5") + line(`${arrow} M${p(x + 9, y + 8)} L${p(x + 13, y + 8)} M${p(x + 11, y + 6)} L${p(x + 11, y + 10)}`);
    case "TriggeringRelationship":
      return line(diag) + closed(`${arrow} Z`, "#000000");
    case "FlowRelationship":
      return dashed(diag, "3 1.5") + closed(`${arrow} Z`, "#000000");
    case "AssociationRelationship":
      return line(diag);
    default:
      return "";
  }
}

/** `JunctionFigure` icon delegate. */
/** The icon of a relationship type on its own (16 px), as the legend draws it. */
export function relationshipIcon(kind: string): SVGSVGElement {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("class", "icon");
  svg.setAttribute("width", "16");
  svg.setAttribute("height", "16");
  svg.setAttribute("viewBox", "0 0 16 16");
  svg.innerHTML = relationIcon(kind, 1, 1);
  return svg;
}

function junctionIcon(x: number, y: number, bg: string | null): string {
  const c = bg ?? "#000000";
  const sq = (dx: number, dy: number) => `<rect x="${fmt(x + dx + 0.5)}" y="${fmt(y + dy + 0.5)}" width="2" height="2" fill="none" stroke="${c}"/>`;
  return (
    sq(2, 2) +
    sq(2, 12) +
    sq(14, 7) +
    `<path d="M${p(x + 4, y + 4)} L${p(x + 6, y + 6)} M${p(x + 10, y + 8)} L${p(x + 14, y + 8)} M${p(x + 4, y + 12)} L${p(x + 6, y + 10)}" fill="none" stroke="${c}"/>` +
    `<ellipse cx="${fmt(x + 8)}" cy="${fmt(y + 8)}" rx="3" ry="3" fill="${c}"/>`
  );
}

/** One row's icon at the legend origin. */
function icon(e: LegendEntry, iconX: number, midY: number, scheme: number, imageUrl?: (path: string) => string | undefined): string {
  if (e.image) {
    const url = imageUrl?.(e.image);
    return url ? `<image href="${url}" x="${fmt(iconX + 4)}" y="${fmt(midY - 8)}" width="16" height="16"/>` : "";
  }
  if (e.relationship) return relationIcon(e.kind, iconX + 4, midY - 7);
  // COLORS_CORE: Archi's default fill of the type; COLORS_USER: the user's default (Beam has none: the same).
  const bg = scheme === 0 ? null : defaultFill(e.kind, "DiagramObject");
  const [lx, ly] = LEGEND_ORIGIN[e.kind] ?? [0, 0];
  const ox = iconX + lx;
  const oy = midY + ly;
  if (e.kind === "Junction") return junctionIcon(ox, oy, bg);
  const fig = figureFor(e.kind);
  const [dx, dy] = ORIGIN[e.kind] ?? [0, 0];
  if (!fig.icon) return "";
  // Drawn as a corner icon on a 120 × 55 box, then moved so its origin lands on the legend's.
  const box: Box = { x: 0, y: 0, width: 120, height: 55 };
  const svg = fig.icon(box, { fill: bg ?? "none", line: "#000000", darker: bg ?? "none", icon: "#000000" });
  return `<g transform="translate(${fmt(ox - (120 - dx))},${fmt(oy - dy)})">${bg ? withBackground(e.kind, svg, bg) : svg}</g>`;
}

export interface LegendText {
  x: number;
  y: number;
  text: string;
}

/**
 * The rows of a legend inside `b`: icon markup plus the texts (drawn by the caller in the figure's
 * font and colour). `textWidth` measures a label in that font, `fontHeight` is its line height.
 * `width` and `height` are what the rows need (Archi's Default Size of a legend).
 */
export function legendRows(
  b: Box,
  legend: RenderLegend,
  textWidth: (s: string) => number,
  fontHeight: number,
  imageUrl?: (path: string) => string | undefined,
): { icons: string; texts: LegendText[]; width: number; height: number } {
  const rows = Math.max(1, legend.options.rowsPerColumn);
  const step = Math.max(fontHeight, VERTICAL_SPACING);
  const half = Math.trunc(step / 2);
  const textDy = Math.max(0, Math.trunc((VERTICAL_SPACING - fontHeight) / 2));
  let iconX = b.x + LEFT_MARGIN;
  let textX = iconX + ICON_MARGIN;
  let y = b.y + VERTICAL_START;
  let maxText = 0;
  let widthOffset = 0;
  let height = 0;
  let icons = "";
  const texts: LegendText[] = [];
  const baseline = textDy + Math.round((fontHeight * 3) / 4);
  legend.entries.forEach((e, i) => {
    if (i !== 0 && i % rows === 0) {
      y = b.y + VERTICAL_START;
      widthOffset += legend.options.widthOffset;
      iconX += widthOffset;
      textX += widthOffset;
      maxText = 0;
    }
    maxText = Math.max(textWidth(e.label), maxText);
    widthOffset = Math.ceil(maxText) + LEFT_MARGIN + ICON_MARGIN;
    icons += icon(e, iconX, y + half, legend.options.colorScheme, imageUrl);
    texts.push({ x: textX, y: y + baseline, text: e.label });
    y += step;
    height = Math.max(y - b.y + VERTICAL_START, height);
  });
  return { icons, texts, width: iconX + widthOffset - b.x, height };
}
