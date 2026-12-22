// Junction, note and group figures (knowledge/archi-internals/rendering.md §7), translated from
// com.archimatetool.editor/diagram/figures/elements/JunctionFigure.java and
// diagram/figures/diagram/NoteFigure.java, GroupFigure.java.
import { fmt } from "./shapes";
import type { Box, Colors } from "./types";

/**
 * `JunctionFigure#paintFigure`. And: `fillOval(bounds)` in the fill colour. Or: the oval outline
 * only, in the line colour and line width, on the bounds after `applyLineWidthOffset` (on screen
 * the outline stays inside the bounds: radius (size - lineWidth) / 2).
 */
export function junction(b: Box, c: Colors, or: boolean, lineWidth = 1): string {
  const cx = fmt(b.x + b.width / 2);
  const cy = fmt(b.y + b.height / 2);
  if (!or) return `<ellipse class="junction-and" cx="${cx}" cy="${cy}" rx="${fmt(b.width / 2)}" ry="${fmt(b.height / 2)}" fill="${c.fill}"/>`;
  const rx = Math.max(0, (b.width - lineWidth) / 2);
  const ry = Math.max(0, (b.height - lineWidth) / 2);
  // pointer-events: the hollow inside still selects the junction, as Archi hit-tests the bounds.
  return `<ellipse class="junction-or" cx="${cx}" cy="${cy}" rx="${fmt(rx)}" ry="${fmt(ry)}" fill="none" stroke="${c.line}" stroke-width="${lineWidth}" pointer-events="visible"/>`;
}
