// Where a figure's image goes (story 107): Archi's IconicDelegate with the areas and offsets of the
// figure classes (diagram/figures/**/*Figure.java, the callers of drawIconImage). Compared with
// Archi for every element type in web/unit/figure-image.test.mjs. No DOM (tested in Node).

import type { RenderNode } from "../generated/RenderNode";
import type { Box } from "./types";

type ImageFigure = Pick<
  RenderNode,
  "kind" | "element_kind" | "figure_type" | "border_type" | "line_width" | "line_style" | "image_position" | "x" | "y" | "width" | "height"
>;

/** `IIconic.ICON_POSITION_FILL`. */
export const FILL = 9;

/** Java's integer division. */
const div = (a: number, b: number) => Math.trunc(a / b);

/** `applyLineWidthOffset` at 100 %, without the half-pixel translation of odd widths. */
function shrunk(b: Box, lineWidth: number): Box {
  if (b.width < 5 || b.height < 5) return { ...b };
  if (lineWidth % 2) return { ...b, width: b.width - lineWidth, height: b.height - lineWidth };
  const s = lineWidth / 2;
  return { x: b.x + s, y: b.y + s, width: b.width - 2 * s, height: b.height - 2 * s };
}

const MOTIVATION = new Set(["Stakeholder", "Driver", "Assessment", "Goal", "Outcome", "Principle", "Requirement", "Constraint", "Meaning", "Value"]);
/** Drawn with rounded corners as a box with icon: the image lies in the figure's bounds, not inside its outline. */
const ROUNDED = /Process$|Function$|Interaction$|Event$|Service$|^(Capability|ValueStream|CourseOfAction|WorkPackage|Grouping)$/;
const OBJECTS = new Set(["BusinessObject", "DataObject", "Contract", "Product"]);

/** The area the image is placed in, and how far each edge moves in (top, right, bottom, left). */
function area(n: ImageFigure, tab: number): { area: Box; offsets?: [number, number, number, number] } {
  const bounds: Box = { x: n.x, y: n.y, width: n.width, height: n.height };
  const rect = shrunk(bounds, n.line_width);
  // Rectangles and motivation elements use their bounds when they have no outline.
  const outline = n.line_style === 3 ? bounds : rect;
  const inset = (b: Box, dx: number, dy: number, dw: number, dh: number): Box => ({ x: b.x + dx, y: b.y + dy, width: b.width - dw, height: b.height - dh });
  if (n.kind === "Group") return { area: bounds, offsets: n.border_type === 0 ? [tab, 0, 0, 0] : undefined };
  if (n.kind === "Note") return { area: n.border_type === 1 ? outline : bounds };
  const kind = n.element_kind ?? "";
  const [w, h] = [rect.width, rect.height];
  if (n.figure_type !== 1) {
    if (MOTIVATION.has(kind)) return { area: inset(outline, 5, 5, 10, 10) };
    return { area: ROUNDED.test(kind) ? bounds : outline };
  }
  if (OBJECTS.has(kind)) return { area: rect };
  const [row, col] = [div(n.image_position, 3), n.image_position % 3];
  if (kind.endsWith("Process")) return { area: bounds, offsets: [div(h, 5) + 1, Math.trunc(w * 0.2), div(h, 5) + 1, 0] };
  if (kind.endsWith("Function")) return { area: bounds, offsets: [col === 1 ? 0 : div(h, 5), 0, col === 1 ? div(h, 5) : div(div(h, 5), 3), 0] };
  if (kind.endsWith("Service")) {
    const [aw, ah] = serviceArc(bounds);
    return { area: inset(rect, div(aw, 6), div(ah, 6), div(aw, 3), div(ah, 3)) };
  }
  switch (kind) {
    case "ApplicationComponent":
      return { area: bounds, offsets: [0, 0, 0, 20] };
    case "Node":
      return { area: inset(rect, 0, 14, 14, 14) };
    case "Device":
      return { area: inset(rect, 3, 3, 6, div(h, 5) + 6) };
    case "Value":
      return { area: bounds, offsets: row === 1 || col === 1 ? undefined : [div(h, 6), div(w, 6), div(h, 6), div(w, 6)] };
    case "ValueStream": {
      const point = Math.min(div(h, 2), div(w, 2));
      return { area: bounds, offsets: row === 1 ? [0, 10, 0, point] : [0, point, 0, 10] };
    }
    case "Grouping":
      return { area: bounds, offsets: [tab, 0, 0, 0] };
    default:
      return { area: bounds };
  }
}

/** `ServiceFigureDelegate.getArc`. */
function serviceArc(b: Box): [number, number] {
  return [Math.min(b.height, div(b.width * 8, 10)), b.height];
}

/**
 * The box a figure's image is drawn in: at its pixel size at one of nine positions, or covering the
 * figure with its aspect ratio kept (FILL). `tab` = the height of a group's tab.
 */
export function imageBox(n: ImageFigure, [iw, ih]: [number, number], tab = 18): Box {
  const { area: a, offsets } = area(n, tab);
  if (n.image_position === FILL) {
    const f = usesOutline(n) ? a : { x: n.x, y: n.y, width: n.width, height: n.height };
    const [image, figure] = [iw / ih, f.width / f.height];
    const width = Math.trunc(image < figure ? f.width : f.height * image);
    const height = Math.trunc(image < figure ? f.width / image : f.height);
    return { x: f.x - div(width, 2) + div(f.width, 2), y: f.y - div(height, 2) + div(f.height, 2), width, height };
  }
  const [top, right, bottom, left] = offsets ?? [0, 0, 0, 0];
  const place = (at: number, size: number, image: number, side: number, first: number, last: number) =>
    side === 0 ? at + first : side === 1 ? at + div(size - image, 2) : at + size - image - last;
  return {
    x: place(a.x, a.width, iw, n.image_position % 3, left, right),
    y: place(a.y, a.height, ih, div(n.image_position, 3), top, bottom),
    width: iw,
    height: ih,
  };
}

/** Figures whose image is clipped and stretched inside the outline (`RectangleFigureDelegate`). */
function usesOutline(n: ImageFigure): boolean {
  if (n.kind === "Group") return false;
  if (n.kind === "Note") return n.border_type === 1;
  const kind = n.element_kind ?? "";
  return n.figure_type === 1 ? OBJECTS.has(kind) : !MOTIVATION.has(kind) && !ROUNDED.test(kind);
}
