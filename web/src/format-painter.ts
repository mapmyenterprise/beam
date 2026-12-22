// Archi's Format Painter (`FormatPainterTool`, `FormatPainterInfo`, story 90b): the tool first picks up
// the appearance of a figure or connection, then pastes it onto every figure or connection clicked,
// one undo step each, until another tool is chosen. What is copied, and how, is the core's
// (crates/archimate-core/src/edit/format.rs), checked against real Archi. Like Archi, the picked-up
// format is kept when the tool is left and in other views; a double-click on the tool's button or on
// empty canvas clears it.

import { t } from "./i18n";
import { defaultFill } from "./notation";
import type { FormatSource } from "./generated/FormatSource";

let picked: FormatSource | null = null;

/** The format picked up, if any. */
export function primed(): FormatSource | null {
  return picked;
}

/** The colour Archi tints its cursor with: the source's fill colour, a connection's line colour. */
export function formatColor(f: FormatSource): string {
  const attr = (k: string) => f.attrs.find(([key]) => key === k)?.[1];
  if (f.kind === "relationship" || f.kind === "connection") return attr("lineColor") ?? "#000000";
  const objectKind = f.kind === "group" ? "Group" : f.kind === "reference" ? "DiagramModelReference" : f.kind === "note" ? "Note" : "DiagramObject";
  return attr("fillColor") ?? defaultFill(f.element ?? null, objectKind);
}

/** Pick up `f` (`updateWithSourceComponent`) or clear it (`reset`); the button shows the state. */
export function setPrimed(f: FormatSource | null, button: HTMLElement) {
  picked = f;
  button.classList.toggle("primed", !!f);
  button.style.setProperty("--format-color", f ? formatColor(f) : "transparent");
  button.title = f
    ? t("Format Painter (primed): click figures or connections to paste the format; double-click here or on empty canvas to clear")
    : t("Format Painter (empty): click a figure or connection to copy its format");
}

/** The hint line while the tool is active. */
export function formatHint(): string {
  return picked
    ? t("Click figures or connections to paste the format (double-click empty canvas to clear, Esc to stop)")
    : t("Click a figure or connection to copy its format");
}
