// Junction, note and group figures (knowledge/archi-internals/rendering.md §7), translated from
// com.archimatetool.editor/diagram/figures/elements/JunctionFigure.java and
// diagram/figures/diagram/NoteFigure.java, GroupFigure.java.
import type { RenderNode } from "../generated/RenderNode";
import { derivedLine, fmt, inner } from "./shapes";
import type { Box, Colors } from "./types";

/**
 * `AbstractDiagramModelObjectFigure#getLineColor`: derived from the fill colour unless the feature
 * `deriveElementLineColor` is false; then the stored line colour, else Archi's default (black for a
 * junction). A line colour stored while "derive" is on does not show.
 */
export function lineColour(n: Pick<RenderNode, "derive_line_color" | "line_color" | "element_kind">, fill: string): string {
  return n.derive_line_color ? derivedLine(fill) : (n.line_color ?? defaultLine(n.element_kind));
}

/** Archi's default line colour (`ColorFactory.getDefaultLineColor`, `JunctionUIProvider`). */
export const defaultLine = (elementKind: string | null): string => (elementKind === "Junction" ? "#000000" : "#5c5c5c");

/** `IBorderType`: notes 0 dog ear, 1 rectangle, 2 none; groups 0 tabbed, 1 rectangle. */
export const BORDER_NONE = 2;

const box = (r: Box, fill: string, stroke: string) =>
  `<rect x="${fmt(r.x)}" y="${fmt(r.y)}" width="${fmt(r.width)}" height="${fmt(r.height)}" fill="${fill}" stroke="${stroke}"/>`;

/**
 * `NoteFigure#paintFigure`. Dog ear: the bottom right corner cut by 13 px. Rectangle. None: the
 * fill over the whole bounds, no outline.
 */
export function note(bounds: Box, outline: Box, c: Colors, border: number): string {
  if (border === BORDER_NONE) return box(bounds, c.fill, "none");
  const r = inner(outline);
  if (border !== 0) return box(r, c.fill, c.line);
  const x2 = r.x + r.width;
  const y2 = r.y + r.height;
  return `<path d="M${fmt(r.x)},${fmt(r.y)} H${fmt(x2)} V${fmt(y2 - 13)} L${fmt(x2 - 13)},${fmt(y2)} H${fmt(r.x)} Z" fill="${c.fill}" stroke="${c.line}"/>`;
}

/**
 * `GroupFigure#drawFigure`. Tabbed: a tab in the darker colour, at least half as wide as the group
 * and as wide as the name; Rectangle: one plain rectangle.
 */
export function group(outline: Box, c: Colors, border: number, nameWidth: number, tabHeight: number): string {
  const r = inner(outline);
  if (border !== 0) return box(r, c.fill, c.line);
  const tabWidth = Math.min(r.width, Math.max(r.width / 2, nameWidth + 8));
  return (
    box({ ...r, width: tabWidth, height: tabHeight }, c.darker, c.line) + box({ ...r, y: r.y + tabHeight, height: r.height - tabHeight }, c.fill, c.line)
  );
}

/**
 * `JunctionFigure#paintFigure`. And: `fillOval(bounds)` in the fill colour. Or: the oval outline
 * only, in the line colour and line width, on the bounds after `applyLineWidthOffset` (on screen
 * the outline stays inside the bounds: radius (size - lineWidth) / 2).
 */
export function junction(b: Box, c: Colors, or: boolean, lineWidth = 1, alpha = 255, lineAlpha = 255): string {
  const opacity = (name: string, a: number) => (a < 255 ? ` ${name}="${fmt(a / 255)}"` : "");
  const cx = fmt(b.x + b.width / 2);
  const cy = fmt(b.y + b.height / 2);
  if (!or) return `<ellipse class="junction-and" cx="${cx}" cy="${cy}" rx="${fmt(b.width / 2)}" ry="${fmt(b.height / 2)}" fill="${c.fill}"${opacity("fill-opacity", alpha)}/>`;
  const rx = Math.max(0, (b.width - lineWidth) / 2);
  const ry = Math.max(0, (b.height - lineWidth) / 2);
  // pointer-events: the hollow inside still selects the junction, as Archi hit-tests the bounds.
  return `<ellipse class="junction-or" cx="${cx}" cy="${cy}" rx="${fmt(rx)}" ry="${fmt(ry)}" fill="none" stroke="${c.line}" stroke-width="${lineWidth}"${opacity("stroke-opacity", lineAlpha)} pointer-events="visible"/>`;
}
