// Archi's property sections for the attributes of relationships and junctions (backlog 95):
// access type, influence strength, directed association, junction type
// (sources/archi/com.archimatetool.editor/src/com/archimatetool/editor/propertysections/
// AccessRelationshipSection, InfluenceRelationshipSection, AssociationRelationshipSection,
// JunctionTypeSection). Each change goes to every selected concept of the same type in one undo
// step (the core's `setAttributes` command).

import type { Inspection } from "./generated/Inspection";
import type { RenderView } from "./generated/RenderView";
import { t } from "./i18n";

/** `null` = back to Archi's default (the attribute is not written). */
export type SetAttribute = (key: "accessType" | "strength" | "directed" | "type", value: string | null) => void;

/** AccessRelationshipSection: the combo order (Access, Read, Write, Read/Write) and the stored values. */
const ACCESS: [number, string][] = [
  [2, t("Access")],
  [1, t("Read")],
  [0, t("Write")],
  [3, t("Read/Write")],
];

function row(label: string, control: HTMLElement): HTMLElement {
  const r = document.createElement("label");
  r.className = control instanceof HTMLInputElement && control.type === "checkbox" ? "attr-row attr-check" : "attr-row";
  const span = document.createElement("span");
  span.textContent = label;
  r.append(span, control);
  return r;
}

function select(field: string, options: [string, string][], value: string, set: (v: string) => void): HTMLSelectElement {
  const sel = document.createElement("select");
  sel.dataset.field = field;
  for (const [v, text] of options) sel.add(new Option(text, v, false, v === value));
  sel.addEventListener("change", () => set(sel.value));
  return sel;
}

/**
 * The rows for the inspected concept; none for other objects. (The core leaves the fields of other
 * types out, which arrives as `undefined` through serde-wasm-bindgen, so the checks test the type.)
 */
export function conceptAttributeRows(info: Inspection, set: SetAttribute): HTMLElement[] {
  if (typeof info.access_type === "number") {
    const sel = select(
      "accessType",
      ACCESS.map(([v, text]) => [String(v), text]),
      String(info.access_type),
      (v) => set("accessType", v === "0" ? null : v),
    );
    return [row(t("Access type"), sel)];
  }
  if (typeof info.strength === "string") {
    // A text field that commits on blur or Enter (Archi's PropertySectionTextControl); Esc reverts.
    const input = document.createElement("input");
    input.value = info.strength;
    input.dataset.field = "strength";
    input.dataset.committed = info.strength;
    input.placeholder = t("Set strength");
    const committed = info.strength;
    input.addEventListener("blur", () => {
      if (input.value !== committed && input.isConnected) setTimeout(() => set("strength", input.value || null));
    });
    input.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape") {
        input.value = committed;
        input.blur();
      } else if (ev.key === "Enter") {
        ev.preventDefault();
        input.blur();
      }
    });
    return [row(t("Strength"), input)];
  }
  if (typeof info.directed === "boolean") {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.checked = info.directed;
    box.dataset.field = "directed";
    box.addEventListener("change", () => set("directed", box.checked ? "true" : null));
    return [row(t("Directed"), box)];
  }
  if (typeof info.junction_type === "string") {
    const sel = select(
      "junctionType",
      [
        ["and", t("And")],
        ["or", t("Or")],
      ],
      info.junction_type,
      (v) => set("type", v === "and" ? null : v),
    );
    return [row(t("Junction type"), sel)];
  }
  return [];
}

/** The selected figures of the kind the inspector shows (all notes, or all groups). */
export function sameKind(look: { ids: string[]; objectKind: string }, view: RenderView | null): string[] {
  return (view?.nodes ?? []).filter((n) => look.ids.includes(n.id) && n.kind === look.objectKind && !n.legend).map((n) => n.id);
}

/**
 * The concepts an attribute change applies to: the inspected one, plus the concepts behind the
 * other selected figures and connections of the same type (Archi's sections act on every
 * selected object the section is shown for).
 */
export function sameTypeConcepts(info: Inspection, view: RenderView | null, selection: ReadonlySet<string>): string[] {
  const selected = [
    ...(view?.nodes ?? []).filter((n) => selection.has(n.id) && n.element_kind === info.kind).map((n) => n.element_id),
    ...(view?.connections ?? []).filter((c) => selection.has(c.id) && c.relationship_kind === info.kind).map((c) => c.relationship_id),
  ].filter((id): id is string => !!id);
  // The inspector shows something other than the canvas selection (e.g. picked in the model tree).
  if (!selected.includes(info.id)) return [info.id];
  return [...new Set([info.id, ...selected])];
}
