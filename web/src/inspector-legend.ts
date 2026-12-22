// The options of a legend in the inspector (backlog 100), as Archi's LegendSection: which concepts
// and specializations it lists, the order, the colours behind the icons, the rows per column and
// the extra width of a column. Archi writes the whole options string to every selected legend.

import type { LegendOptions } from "./generated/LegendOptions";
import type { RenderNode } from "./generated/RenderNode";
import type { RenderView } from "./generated/RenderView";
import type { Command } from "./generated/Command";
import { t } from "./i18n";
import { legendSize } from "./render";

function row(label: string, ...controls: HTMLElement[]): HTMLElement {
  const r = document.createElement("div");
  r.className = "appear-row";
  const span = document.createElement("span");
  span.textContent = label;
  r.append(span, ...controls);
  return r;
}

/** The rows of the "Legend" section; `set` gets the complete new options. */
export function legendOptionRows(options: LegendOptions, set: (options: LegendOptions) => void): HTMLElement[] {
  const check = (key: "elements" | "relations" | "specializationElements" | "specializationRelations", label: string, group: string) => {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.checked = options[key];
    box.dataset.field = `legend-${key}`;
    box.setAttribute("aria-label", `${group}: ${label}`);
    box.addEventListener("change", () => set({ ...options, [key]: box.checked }));
    const l = document.createElement("label");
    l.className = "inline";
    l.append(box, label);
    return l;
  };
  const choice = (key: "sortMethod" | "colorScheme", label: string, values: string[]) => {
    const sel = document.createElement("select");
    sel.dataset.field = `legend-${key}`;
    sel.setAttribute("aria-label", label);
    values.forEach((text, i) => sel.add(new Option(text, String(i), false, i === options[key])));
    sel.addEventListener("change", () => set({ ...options, [key]: Number(sel.value) }));
    return row(label, sel);
  };
  const number = (key: "rowsPerColumn" | "widthOffset", label: string, min: number, max: number) => {
    const input = document.createElement("input");
    Object.assign(input, { type: "number", min: String(min), max: String(max), step: "1", value: String(options[key]) });
    input.dataset.field = `legend-${key}`;
    input.setAttribute("aria-label", label);
    input.addEventListener("change", () => {
      const v = Math.round(Number(input.value));
      if (input.value !== "" && Number.isFinite(v)) set({ ...options, [key]: Math.max(min, Math.min(max, v)) });
      else input.value = String(options[key]);
    });
    return row(label, input);
  };
  const concepts = t("Concepts");
  const specializations = t("Specializations");
  return [
    row(concepts, check("elements", t("Elements"), concepts), check("relations", t("Relationships"), concepts)),
    row(
      specializations,
      check("specializationElements", t("Elements"), specializations),
      check("specializationRelations", t("Relationships"), specializations),
    ),
    choice("sortMethod", t("Sort"), [t("Name"), t("Category")]),
    choice("colorScheme", t("Colour scheme"), [t("None"), t("Core"), t("User")]),
    number("rowsPerColumn", t("Rows per column"), 1, 100),
    number("widthOffset", t("Width offset"), -200, 200),
  ];
}

/** The selected legends. */
export const legendIds = (ids: string[], view: RenderView | null): string[] =>
  (view?.nodes ?? []).filter((n) => n.legend && ids.includes(n.id)).map((n) => n.id);

/**
 * Archi's "Default Size": a legend gets the size of its rows, which only the drawing knows (text
 * widths); the core sizes all other figures. A selection with both is two undo steps.
 */
export function defaultSizeCommands(ids: string[], view: RenderView | null): Command[] {
  const nodes = new Map<string, RenderNode>((view?.nodes ?? []).map((n) => [n.id, n]));
  const legends = legendIds(ids, view);
  const others = ids.filter((id) => !legends.includes(id));
  const changes = legends.flatMap((id) => {
    const n = nodes.get(id)!;
    const parent = n.parent_id ? nodes.get(n.parent_id) : undefined;
    const size = legendSize(n);
    if (size.width === n.width && size.height === n.height) return [];
    return [{ id, x: Math.round(n.x - (parent?.x ?? 0)), y: Math.round(n.y - (parent?.y ?? 0)), ...size }];
  });
  return [...(others.length ? [{ type: "defaultSize", ids: others } as Command] : []), ...(changes.length ? [{ type: "setBounds", changes } as Command] : [])];
}
