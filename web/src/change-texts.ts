// What the lists of changes (Compare, 59; the import review, 61) have in common in words: fields, kinds
// of change and object, values. And small helpers for their pages. All values become text nodes.

import { SIGNS, stateOf, type ObjectGroup } from "./compare-rows";
import type { ComparedField } from "./generated/ComparedField";
import type { ComparedKind } from "./generated/ComparedKind";
import type { FieldDifference } from "./generated/FieldDifference";
import type { ObjectChange } from "./generated/ObjectChange";
import type { ObjectChangeKind } from "./generated/ObjectChangeKind";
import { lang, t } from "./i18n";
import { label } from "./palette";

/** Larger files are not read: the browser's memory for the core ends at 4 GB. */
export const MAX_FILE = 300_000_000;

export const FIELD: Record<ComparedField, string> = {
  id: t("Id"),
  name: t("Name"),
  type: t("Type"),
  documentation: t("Documentation"),
  purpose: t("Purpose"),
  viewpoint: t("Viewpoint"),
  text: t("Text"),
  property: t("Property"),
  specialization: t("Specialization"),
  attribute: t("Attribute"),
  feature: t("Feature"),
  source: t("Source"),
  target: t("Target"),
  folder: t("Folder"),
  shows: t("Shows"),
  view: t("View"),
  parent: t("Placed in"),
  position: t("Position"),
  size: t("Size"),
  bendpoints: t("Bendpoints"),
  image: t("Image"),
  version: t("File format version"),
  other: t("Other parts"),
  order: t("Order"),
  stored: t("Written in the file"),
};

/** The lists an order can be about. */
export const LISTS: Record<string, string> = {
  folders: t("of the folders"),
  contents: t("of the contents"),
  figures: t("of the figures, from back to front"),
  connections: t("of the connections"),
  properties: t("of the properties"),
  incoming: t("of the incoming connections"),
};

export const CHANGE: Record<ObjectChangeKind, string> = { added: t("Added"), removed: t("Removed"), changed: t("Changed"), moved: t("Moved") };

export const OBJECT: Record<ComparedKind, string> = {
  model: t("Model"),
  folder: t("Folder"),
  element: t("Element"),
  relationship: t("Relationship"),
  view: t("View"),
  figure: t("Figure"),
  connection: t("Connection"),
  other: t("Other content"),
};

export const OBJECTS: Record<ComparedKind, string> = {
  model: t("Model"),
  folder: t("Folders"),
  element: t("Elements"),
  relationship: t("Relationships"),
  view: t("Views"),
  figure: t("Figures"),
  connection: t("Connections"),
  other: t("Other content"),
};

/** The choices of the filter by kind of object. */
export const GROUPS: [ObjectGroup | "", string][] = [
  ["", t("All objects")],
  ["elements", t("Elements")],
  ["relationships", t("Relationships")],
  ["views", t("Views and what is on them")],
  ["structure", t("Model and folders")],
];

/** Stored values of Access relationships (IAccessRelationship). */
export const ACCESS: Record<string, string> = { "0": t("Write"), "1": t("Read"), "2": t("Access"), "3": t("Read/Write") };

export function h<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...children: (Node | string)[]) {
  const e = document.createElement(tag);
  Object.assign(e, props);
  e.append(...children);
  return e;
}

export function button(text: string, action: string, run: () => void, title = "") {
  const b = h("button", { type: "button", textContent: text, title });
  b.dataset.action = action;
  b.addEventListener("click", run);
  return b;
}

/** Let the page paint what was just changed. */
export const painted = () =>
  new Promise<void>((resolve) => {
    // No frame comes while the window is hidden.
    const timer = setTimeout(resolve, 100);
    requestAnimationFrame(() => {
      clearTimeout(timer);
      setTimeout(resolve);
    });
  });

export const count = (n: number) => n.toLocaleString(lang);

const PLAIN = new Map([
  ["DiagramModelConnection", t("Connection")],
  ["DiagramModelReference", t("View reference")],
  ["DiagramModelImage", t("Image")],
]);
/** A type in words, also of a figure or connection that shows no concept. */
export const typeName = (kind: string) => PLAIN.get(kind) ?? label(kind);

/** A name, or the type in brackets for what has none. */
export const nameOr = (name: string | null, kind: string) => name || `(${typeName(kind)})`;

export const fieldName = (f: FieldDifference) =>
  f.field === "order" ? `${FIELD.order} ${LISTS[f.key ?? ""] ?? ""}` : FIELD[f.field] + (f.key ? ` ${f.key}` : "");

/** Is it an Open Exchange file? Told by its namespace, whatever the file is called. */
export const isOpenExchange = (bytes: Uint8Array) =>
  /xmlns(:\w+)?="http:\/\/www\.opengroup\.org\/xsd\/archimate\//.test(new TextDecoder().decode(bytes.subarray(0, 4096)));

/** The bytes of a file, unless it is too large to read. */
export async function readBytes(file: File): Promise<Uint8Array> {
  if (file.size > MAX_FILE) throw new Error(t("the file is too large ({n} MB)", { n: count(Math.round(file.size / 1e6)) }));
  return new Uint8Array(await file.arrayBuffer());
}

export function sign(change: ObjectChangeKind | null): HTMLElement {
  // A folder or view that only holds changes has no sign of its own.
  const e = h("span", { className: `cmp-sign ${change ?? "none"}`, title: change ? CHANGE[change] : "" }, change ? SIGNS[change] : "");
  e.setAttribute("aria-hidden", "true");
  return e;
}

/** An object's name as text: "Customer", "(Junction)", "Serving: Order Service → Place Order". */
export function nameOf(c: ObjectChange): string {
  const s = stateOf(c);
  if (c.object === "relationship" || c.object === "connection") {
    const kind = s.kind ? typeName(s.kind) : OBJECT[c.object];
    return `${kind}${s.name ? ` “${s.name}”` : ""}${s.ends ? `: ${s.ends[0]} → ${s.ends[1]}` : ""}`;
  }
  return s.kind && c.object !== "folder" ? nameOr(s.name, s.kind) : s.name || t("(unnamed)");
}

export const isConcept = (c: ObjectChange) => {
  const kind = stateOf(c).kind;
  return (c.object === "element" || c.object === "figure") && !!kind && kind !== "DiagramModelReference" && kind !== "DiagramModelImage";
};

/** What differs, in a few words: the fields of a changed object. */
export function what(c: ObjectChange): string {
  if (c.change === "added" || c.change === "removed") return "";
  const names = [...new Set(c.fields.map(fieldName))];
  return names.slice(0, 3).join(", ") + (names.length > 3 ? ", …" : "");
}

export function describe(c: ObjectChange): string {
  const more = what(c);
  return `${CHANGE[c.change]}: ${nameOf(c)}${more ? ` (${more})` : ""}`;
}
