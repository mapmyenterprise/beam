// Inspector (bottom panel), Archi's Properties view: name, documentation (purpose for the
// model), user properties as an editable table, and for concepts the "Model Relations" and the
// views that show it (Analysis tab). Every change is one undo step in the core.

import type { Inspection as CoreInspection } from "./generated/Inspection";
import type { LegendOptions } from "./generated/LegendOptions";
import type { Property } from "./generated/Property";
import type { Ref } from "./generated/Ref";
import { FONT_NAMES, fontData, parseFont, type FontSpec } from "./font";
import { t } from "./i18n";
import { legendOptionRows } from "./inspector-legend";
import { conceptAttributeRows, type SetAttribute } from "./inspector-relations";
import { defaultLine } from "./notation/diagram";
import { elementIcon, fitIcons, label } from "./palette";

// The inspector's data from the core (query.rs), types generated from the Rust ones (backlog 51).
export type { Property, Ref };
/** One object for the inspector, with what the UI adds: a folder's label expression. */
export type Inspection = CoreInspection & {
  /** Folders: their label expression (labels the concepts and views below them in the tree). */
  label_expression?: string | null;
};

export interface Viewpoint {
  id: string;
  name: string;
}

/** Archi's viewpoints, "None" first (set once from the core). */
let viewpoints: Viewpoint[] = [];
export function setViewpoints(list: Viewpoint[]) {
  viewpoints = list;
}

/** Appearance of the selected figure(s) on the view (all of one kind). */
export interface Appearance {
  /** Diagram object or connection ids the change applies to. */
  ids: string[];
  target: "node" | "connection";
  /** `DiagramObject`, `Group`, `Note`, …; ArchiMate type for element figures. */
  objectKind: string;
  elementKind: string | null;
  fill: string | null;
  defaultFill: string;
  line: string | null;
  /** The line colour comes from the fill colour (Archi's "Derive from fill colour"). */
  deriveLine: boolean;
  /** Notes and groups: `borderType`. */
  borderType: number;
  /** A legend: its options. */
  legend: LegendOptions | null;
  /** Font colour. */
  font: string | null;
  /** Fill opacity (`alpha`) and outline opacity (`lineAlpha`), 0..255. */
  alpha: number;
  lineAlpha: number;
  /** -1 none, 0 top, 1 left, 2 right, 3 bottom. */
  gradient: number;
  /** 1 normal, 2 medium, 3 heavy. */
  lineWidth: number;
  /** 0 solid, 1 dashed, 2 dotted, 3 none (resolved with the figure's default). */
  lineStyle: number;
  iconColor: string | null;
  /** Image objects: border colour (`null` = none). */
  borderColor: string | null;
  /** SWT FontData string (`null` = the default font). */
  fontData: string | null;
  /** Figures that can show an image: its settings (Archi's Image section). */
  image: { path: string | null; source: number; position: number; iconVisible: number; hasIcon: boolean } | null;
  /** An image object with its image, or a figure its image fills: the aspect ratio can be reset. */
  imageFits: boolean;
  /** Connections: the offset of a middle label (`textRelativePosition`). */
  textOffset: number;
  /** Plain connections: the `type` flags (line style, arrowheads); `null` = a relationship is among them. */
  lineType: number | null;
  align: number | null;
  defaultAlign: number;
  position: number | null;
  figureType: number;
  hasType1: boolean;
  bendpoints: number;
  /** The figures' / connections' label expression (Archi's Label tab), of the first one. */
  labelExpression: string | null;
  labelSupported: boolean;
  /** Connections: the name is shown (feature `nameVisible`). */
  nameVisible: boolean;
}

/** The appearance settings the core's `setAppearance` takes (Archi's attribute and feature names). */
export type AppearanceKey =
  | "fillColor"
  | "alpha"
  | "gradient"
  | "lineColor"
  | "deriveElementLineColor"
  | "lineWidth"
  | "lineAlpha"
  | "lineStyle"
  | "iconColor"
  | "iconVisible"
  | "imageSource"
  | "imagePosition"
  | "fontColor"
  | "font"
  | "textAlignment"
  | "textPosition"
  | "textRelativePosition"
  | "borderColor"
  | "type";

export interface InspectorHandlers {
  /** `null` (or the default value) = back to Archi's default (not stored). */
  appearance: (key: AppearanceKey, value: string | null) => void;
  /** Notes and groups: the border type. */
  border: (value: string) => void;
  /** Legends: all options at once, as Archi writes them. */
  legend: (options: LegendOptions) => void;
  /** The image settings, on the selected figures of the same kind. */
  image: (key: "iconVisible" | "imageSource" | "imagePosition", value: string | null) => void;
  chooseImage: () => void;
  clearImage: () => void;
  /** Archi's "Reset Image Aspect Ratio". */
  resetAspectRatio: () => void;
  clearBendpoints: () => void;
  /** Set (or clear with "") the label expression of the figures / connections or of the folder. */
  labelExpression: (value: string) => void;
  /** Connections: show or hide the name. */
  nameVisible: (visible: boolean) => void;
  rename: (name: string) => void;
  documentation: (text: string) => void;
  purpose: (text: string) => void;
  noteText: (text: string) => void;
  addProperty: (index: number | null) => void;
  removeProperty: (index: number) => void;
  setKey: (index: number, key: string) => void;
  setValue: (index: number, value: string) => void;
  moveProperty: (from: number, to: number) => void;
  /** Views: set the viewpoint (`""` = none). */
  viewpoint: (id: string) => void;
  /** Inspect another object (relation, source/target) or open a view. */
  open: (ref: Ref) => void;
  /** Relationship and junction attributes (inspector-relations.ts). */
  attribute: SetAttribute;
  /** Concepts: the Specialization row (specializations.ts). */
  specialization: (info: Inspection) => HTMLElement;
}

const CATEGORY: Record<Inspection["category"], string> = {
  model: t("Model"),
  folder: t("Folder"),
  element: t("Element"),
  relationship: t("Relationship"),
  view: t("View"),
  "diagram-object": t("Diagram object"),
};

/** Field to focus after the next render (e.g. the key of a property just added). */
let pendingFocus: string | null = null;
let lastId: string | null = null;

function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Partial<HTMLElementTagNameMap[K]> & { dataset?: Record<string, string> } = {},
  ...children: (Node | string)[]
) {
  const e = document.createElement(tag);
  const { dataset, ...rest } = props;
  Object.assign(e, rest);
  if (dataset) Object.assign(e.dataset, dataset);
  e.append(...children);
  return e;
}

/**
 * A text field that commits on change (blur, Enter; Ctrl+Enter in a textarea) and reverts on Esc.
 * `field` identifies it across re-renders so focus survives the refresh after a commit.
 */
function field(kind: "input" | "textarea", field: string, value: string, commit: (v: string) => void, attrs: Record<string, string> = {}) {
  const e = document.createElement(kind);
  e.value = value;
  e.dataset.field = field;
  e.dataset.committed = value;
  for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v);
  // On blur rather than `change`: text carried over a re-render is set programmatically, which
  // never fires `change`. Deferred: with Tab, focus moves to the next field after the blur;
  // committing re-renders the panel, which restores focus to whatever field is focused by then.
  e.addEventListener("blur", () => {
    const v = e.value;
    if (v !== value && e.isConnected) setTimeout(() => commit(v));
  });
  e.addEventListener("keydown", (ev) => {
    const ke = ev as KeyboardEvent;
    if (ke.key === "Escape") {
      e.value = value;
      e.blur();
    } else if (ke.key === "Enter" && (kind === "input" || ke.ctrlKey)) {
      ke.preventDefault();
      e.blur();
    }
  });
  return e;
}

function refLink(ref: Ref, handlers: InspectorHandlers) {
  const a = h("button", { className: "ref", title: label(ref.kind) });
  if (ref.kind && ref.kind !== "view" && !ref.kind.endsWith("Relationship")) a.appendChild(elementIcon(ref.kind));
  a.append(ref.name || `(${label(ref.kind)})`);
  a.addEventListener("click", () => handlers.open(ref));
  return a;
}

function colourRow(title: string, field: string, value: string | null, fallback: string, set: (v: string | null) => void) {
  const input = h("input", { type: "color", value: value ?? fallback });
  input.dataset.field = field;
  input.setAttribute("aria-label", title);
  input.addEventListener("change", () => set(input.value));
  const reset = h("button", { className: "link", disabled: value === null, title: t("Back to Archi's default") }, t("Default"));
  reset.addEventListener("click", () => set(null));
  return h("div", { className: "appear-row" }, h("span", {}, title), input, h("span", { className: "muted small" }, value ?? "default"), reset);
}

/**
 * Archi's `LineColorComposite`: "Derive from fill colour" on (the default) switches the colour off;
 * a colour stored before stays in the file.
 */
function lineColourRows(a: Appearance, set: (key: AppearanceKey) => (v: string | null) => void): HTMLElement[] {
  const row = colourRow(t("Line colour"), "lineColor", a.line, defaultLine(a.elementKind), set("lineColor"));
  if (a.deriveLine) row.querySelectorAll<HTMLInputElement | HTMLButtonElement>("input, button").forEach((e) => (e.disabled = true));
  const derive = h("input", { type: "checkbox", checked: a.deriveLine });
  derive.dataset.field = "deriveElementLineColor";
  derive.addEventListener("change", () => set("deriveElementLineColor")(derive.checked ? null : "false"));
  return [row, h("label", { className: "appear-row" }, derive, h("span", {}, t("Derive from fill colour")))];
}

/** Archi's NoteBorderTypeSection and GroupBorderTypeSection. */
const BORDER: Record<string, [number, string][]> = {
  Note: [
    [0, t("Dog Ear")],
    [1, t("Rectangle")],
    [2, t("None")],
  ],
  Group: [
    [0, t("Tabbed")],
    [1, t("Rectangle")],
  ],
};

function choiceRow(title: string, field: string, options: [number, string][], value: number, defaultValue: number, set: (v: string | null) => void) {
  const sel = h("select");
  sel.dataset.field = field;
  sel.setAttribute("aria-label", title);
  for (const [v, text] of options) sel.add(new Option(text, String(v), false, v === value));
  sel.addEventListener("change", () => set(Number(sel.value) === defaultValue ? null : sel.value));
  return h("div", { className: "appear-row" }, h("span", {}, title), sel);
}

const ALIGN: [number, string][] = [
  [1, t("Left")],
  [2, t("Centre")],
  [4, t("Right")],
];
const POSITION: [number, string][] = [
  [0, t("Top")],
  [1, t("Centre")],
  [2, t("Bottom")],
];

/** Archi's DiagramConnectionLabelPositionSection; the offsets are Draw2d's PositionConstants. */
const LABEL_POSITION: [number, string][] = [
  [0, t("Source")],
  [1, t("Middle")],
  [2, t("Target")],
];
const LABEL_OFFSET: [number, string][] = [
  [2, t("Centre")],
  [1, t("North")],
  [4, t("South")],
  [16, t("East")],
  [8, t("West")],
  [17, t("North East")],
  [9, t("North West")],
  [20, t("South East")],
  [12, t("South West")],
];

function labelPositionRows(a: Appearance, set: (key: AppearanceKey) => (v: string | null) => void): HTMLElement[] {
  const position = a.position ?? 1;
  const offset = choiceRow(t("Label offset"), "textRelativePosition", LABEL_OFFSET, a.textOffset, Number.NaN, set("textRelativePosition"));
  // It applies to a label in the middle only.
  offset.querySelector("select")!.disabled = position !== 1;
  return [choiceRow(t("Label position"), "textPosition", LABEL_POSITION, position, Number.NaN, set("textPosition")), offset];
}

/** Archi's DiagramConnectionLineStyleSection: three choices that make up the `type` of a plain connection. */
function lineTypeRows(type: number, set: (v: string | null) => void): HTMLElement[] {
  const arrows = (fill: number, line: number, hollow: number): [number, string][] => [
    [0, t("None")],
    [fill, t("Fill")],
    [hollow, t("Hollow")],
    [line, t("Line")],
  ];
  const parts: { title: string; field: string; options: [number, string][] }[] = [
    {
      title: t("Line style"),
      field: "lineStyle",
      options: [
        [0, t("Solid")],
        [2, t("Dashed")],
        [4, t("Dotted")],
      ],
    },
    { title: t("Source arrow"), field: "sourceArrow", options: arrows(8, 128, 32) },
    { title: t("Target arrow"), field: "targetArrow", options: arrows(1, 64, 16) },
  ];
  const values = parts.map((p) => p.options.find(([v]) => v && type & v)?.[0] ?? 0);
  return parts.map((p, i) =>
    choiceRow(p.title, p.field, p.options, values[i], Number.NaN, (v) => set(String(values.reduce((all, other, k) => all | (k === i ? Number(v) : other), 0)))),
  );
}

/** Archi's Label tab: the label expression (`${name}`, `${property:key}`, …; see Archi's help). */
function labelRows(a: Appearance, handlers: InspectorHandlers): HTMLElement[] {
  const rows: HTMLElement[] = [];
  if (a.target === "connection") {
    const show = h("input", { type: "checkbox", checked: a.nameVisible });
    show.dataset.field = "nameVisible";
    show.addEventListener("change", () => handlers.nameVisible(show.checked));
    rows.push(h("label", { className: "appear-row" }, show, h("span", {}, t("Show name"))));
  }
  if (a.labelSupported) {
    const area = field("textarea", "labelExpression", a.labelExpression ?? "", handlers.labelExpression, {
      rows: "2",
      placeholder: "e.g. ${name}\n${property:Owner}",
      "aria-label": t("Label expression"),
    });
    rows.push(h("label", { className: "label-expr" }, t("Label expression"), area));
  }
  return rows;
}
/** A 0..255 opacity (Archi's spinner: step 5); commits on change. */
function opacityRow(title: string, field: string, value: number, set: (v: string | null) => void) {
  const input = h("input", { type: "number", min: "0", max: "255", step: "5", value: String(value) });
  input.dataset.field = field;
  input.setAttribute("aria-label", title);
  input.addEventListener("change", () => {
    const v = Math.max(0, Math.min(255, Math.round(Number(input.value))));
    if (Number.isFinite(v)) set(String(v));
  });
  return h("div", { className: "appear-row" }, h("span", {}, title), input);
}

/** Archi's FontSection: face, size, bold, italic ("Default" = not stored), then the font colour. */
function fontRows(a: Appearance, set: (key: AppearanceKey) => (v: string | null) => void): HTMLElement[] {
  const f = parseFont(a.fontData);
  const commit = (change: Partial<FontSpec>) => set("font")(fontData({ ...f, ...change }));
  const face = h("select");
  face.dataset.field = "fontName";
  face.setAttribute("aria-label", t("Font"));
  for (const name of FONT_NAMES.includes(f.name) ? FONT_NAMES : [f.name, ...FONT_NAMES]) face.add(new Option(name, name, false, name === f.name));
  face.addEventListener("change", () => commit({ name: face.value }));
  const size = h("input", { type: "number", min: "4", max: "72", step: "1", value: String(f.size), className: "font-size" });
  size.dataset.field = "fontSize";
  size.setAttribute("aria-label", t("Font size"));
  size.addEventListener("change", () => {
    const v = Number(size.value);
    if (v >= 1 && v <= 400) commit({ size: v });
  });
  const style = (label: string, field: string, on: boolean, change: (v: boolean) => Partial<FontSpec>) => {
    const box = h("input", { type: "checkbox", checked: on });
    box.dataset.field = field;
    box.addEventListener("change", () => commit(change(box.checked)));
    return h("label", { className: "inline" }, box, label);
  };
  const reset = h("button", { className: "link", disabled: a.fontData === null, title: t("Back to Archi's default") }, t("Default"));
  reset.addEventListener("click", () => set("font")(null));
  return [
    h("div", { className: "appear-row" }, h("span", {}, t("Font")), face, size, reset),
    h(
      "div",
      { className: "appear-row" },
      h("span", {}),
      style(t("Bold"), "fontBold", f.bold, (bold) => ({ bold })),
      style(t("Italic"), "fontItalic", f.italic, (italic) => ({ italic })),
    ),
    colourRow(t("Font colour"), "fontColor", a.font, "#000000", set("fontColor")),
  ];
}

const GRADIENT: [number, string][] = [
  [-1, t("None")],
  [0, t("Top")],
  [1, t("Left")],
  [2, t("Right")],
  [3, t("Bottom")],
];
const LINE_WIDTH: [number, string][] = [
  [1, t("Normal")],
  [2, t("Medium")],
  [3, t("Heavy")],
];
const LINE_STYLE: [number, string][] = [
  [0, t("Solid")],
  [1, t("Dashed")],
  [2, t("Dotted")],
  [3, t("None")],
];

const IMAGE_POSITION: [number, string][] = [
  [0, t("Top Left")],
  [1, t("Top Centre")],
  [2, t("Top Right")],
  [3, t("Middle Left")],
  [4, t("Middle Centre")],
  [5, t("Middle Right")],
  [6, t("Bottom Left")],
  [7, t("Bottom Centre")],
  [8, t("Bottom Right")],
  [9, t("Fill the figure")],
];

/** Archi's ImageSourceSection, IconSection, DiagramModelImageSection and IconVisibleSection. */
function imageRows(a: Appearance, handlers: InspectorHandlers): HTMLElement[] {
  const image = a.image;
  if (!image) return [];
  const rows: HTMLElement[] = [];
  const choice = (title: string, key: "iconVisible" | "imageSource" | "imagePosition", options: [number, string][], value: number) =>
    choiceRow(title, key, options, value, Number.NaN, (v) => handlers.image(key, v));
  const element = a.objectKind === "DiagramObject";
  if (element)
    rows.push(
      choice(
        t("Image source"),
        "imageSource",
        [
          [0, t("From Specialization")],
          [1, t("Custom")],
        ],
        image.source,
      ),
    );
  // An element shows its own image only when the source says so (IconSection.refreshButton).
  const off = element && image.source !== 1;
  const choose = h("button", { disabled: off }, t("Choose…"));
  choose.dataset.field = "chooseImage";
  choose.addEventListener("click", handlers.chooseImage);
  const clear = h("button", { disabled: off || !image.path }, t("Remove Image"));
  clear.addEventListener("click", handlers.clearImage);
  rows.push(h("div", { className: "appear-row" }, h("span", {}, t("Image")), choose), h("div", { className: "appear-row" }, h("span", {}), clear));
  if (a.objectKind !== "DiagramModelImage") rows.push(choice(t("Image position"), "imagePosition", IMAGE_POSITION, image.position));
  if (image.hasIcon)
    rows.push(
      choice(
        t("Show icon"),
        "iconVisible",
        [
          [0, t("If no image defined")],
          [1, t("Always")],
          [2, t("Never")],
        ],
        image.iconVisible,
      ),
    );
  return rows;
}

function appearanceColumn(a: Appearance, handlers: InspectorHandlers): HTMLElement {
  const col = h("div", { className: "insp-col insp-appear" });
  const n = a.ids.length;
  col.appendChild(h("div", { className: "insp-title" }, n > 1 ? t("Appearance ({n} figures)", { n }) : t("Appearance")));
  const set = (key: AppearanceKey) => (v: string | null) => handlers.appearance(key, v);
  // The core stores a value equal to Archi's default as "not set", so explicit values are sent.
  const choice = (title: string, key: AppearanceKey, options: [number, string][], value: number) => choiceRow(title, key, options, value, Number.NaN, set(key));
  if (a.target === "connection") {
    col.append(
      colourRow(t("Line colour"), "lineColor", a.line, "#000000", set("lineColor")),
      choice(t("Line width"), "lineWidth", LINE_WIDTH, a.lineWidth),
      ...(a.lineType === null ? [] : lineTypeRows(a.lineType, set("type"))),
      ...fontRows(a, set),
      ...labelPositionRows(a, set),
    );
    const straighten = h("button", { disabled: a.bendpoints === 0 || n > 1 }, t("Remove all bendpoints"));
    straighten.addEventListener("click", handlers.clearBendpoints);
    col.append(
      h("div", { className: "appear-row" }, h("span", {}, t("Bendpoints")), h("span", { className: "muted" }, String(a.bendpoints)), straighten),
      h("p", { className: "muted small" }, t("Drag a square to move a bendpoint, a dot to add one. Right-click a bendpoint to remove it.")),
    );
    col.append(...labelRows(a, handlers));
    return col;
  }
  if (a.legend) col.append(...legendOptionRows(a.legend, handlers.legend));
  // Which sections Archi shows depends on the object (its UI provider's shouldExposeFeature).
  const image = a.objectKind === "DiagramModelImage";
  const junction = a.elementKind === "Junction";
  if (!image) col.append(colourRow(t("Fill colour"), "fillColor", a.fill, a.defaultFill, set("fillColor")));
  if (!image) col.append(...lineColourRows(a, set));
  if (junction) {
    col.append(
      opacityRow(t("Fill opacity"), "alpha", a.alpha, set("alpha")),
      choice(t("Line width"), "lineWidth", LINE_WIDTH, a.lineWidth),
      opacityRow(t("Line opacity"), "lineAlpha", a.lineAlpha, set("lineAlpha")),
    );
  } else {
    if (!image) col.append(choice(t("Gradient"), "gradient", GRADIENT, a.gradient));
    col.append(opacityRow(t("Fill opacity"), "alpha", a.alpha, set("alpha")));
    if (image) col.append(colourRow(t("Border colour"), "borderColor", a.borderColor, "#000000", set("borderColor")));
    col.append(
      choice(t("Line width"), "lineWidth", LINE_WIDTH, a.lineWidth),
      opacityRow(t("Line opacity"), "lineAlpha", a.lineAlpha, set("lineAlpha")),
      choice(t("Line style"), "lineStyle", LINE_STYLE, a.lineStyle),
    );
  }
  const borders = BORDER[a.objectKind];
  if (borders && !a.legend) col.append(choiceRow(t("Border"), "borderType", borders, a.borderType, Number.NaN, (v) => handlers.border(v!)));
  if (a.objectKind === "DiagramObject" && !junction) col.append(colourRow(t("Icon colour"), "iconColor", a.iconColor, "#000000", set("iconColor")));
  col.append(...imageRows(a, handlers));
  if (image || a.imageFits) {
    const reset = h("button", { disabled: !a.imageFits }, t("Reset Image Aspect Ratio"));
    reset.addEventListener("click", handlers.resetAspectRatio);
    col.append(h("div", { className: "appear-row" }, h("span", {}), reset));
  }
  if (!junction && !image) {
    if (!a.legend) {
      col.append(
        choiceRow(t("Text alignment"), "textAlignment", ALIGN, a.align ?? a.defaultAlign, Number.NaN, set("textAlignment")),
        choiceRow(t("Text position"), "textPosition", POSITION, a.position ?? 0, Number.NaN, set("textPosition")),
      );
    }
    col.append(...fontRows(a, set));
  }
  if (a.hasType1) {
    col.append(
      choiceRow(
        t("Figure"),
        "type",
        [
          [0, t("Rectangle with icon")],
          [1, t("ArchiMate shape")],
        ],
        a.figureType,
        0,
        set("type"),
      ),
    );
  }
  col.append(...labelRows(a, handlers));
  return col;
}

export function renderInspector(
  host: HTMLElement,
  info: Inspection | null,
  propertyKeys: string[],
  handlers: InspectorHandlers,
  appearance: Appearance | null = null,
) {
  // Keep the caret where it was if the same object is shown again (a refresh after a commit).
  const active = document.activeElement as HTMLInputElement | null;
  // A re-render can land while the user is typing in another field (e.g. Tab commits the key, then
  // the value is typed): keep that field's uncommitted text too.
  const keep =
    info && info.id === lastId && active && host.contains(active)
      ? {
          field: active.dataset.field,
          start: active.selectionStart,
          end: active.selectionEnd,
          typed: active.dataset.committed !== undefined && active.value !== active.dataset.committed ? active.value : null,
        }
      : null;
  lastId = info?.id ?? null;

  if (!info) {
    host.replaceChildren(h("p", { className: "hint" }, t("Nothing selected.")));
    return;
  }

  // ── header ──
  const head = h("div", { className: "insp-head" });
  if (info.category === "element") head.appendChild(elementIcon(info.kind));
  head.append(
    h("strong", {}, info.name || (info.category === "model" ? t("(unnamed model)") : `(${label(info.kind)})`)),
    h("span", { className: "muted" }, info.category === "element" || info.category === "relationship" ? label(info.kind) : CATEGORY[info.category]),
  );

  // ── main: name + documentation / purpose ──
  const main = h("div", { className: "insp-col insp-main" });
  if (info.kind !== "Note" || info.legend) {
    const name = field("input", "name", info.name, handlers.rename);
    if (info.fixed_name) (name as HTMLInputElement).readOnly = true;
    main.append(h("label", {}, t("Name"), name));
  }
  if (info.category === "view" && info.viewpoint !== null) {
    // Archi's ViewpointSection: an unknown id shows as None (ViewpointManager falls back to it).
    const current = viewpoints.some((v) => v.id === info.viewpoint) ? info.viewpoint : "";
    const sel = h("select");
    sel.dataset.field = "viewpoint";
    for (const v of viewpoints) sel.add(new Option(v.name, v.id, false, v.id === current));
    sel.addEventListener("change", () => handlers.viewpoint(sel.value));
    main.append(h("label", {}, t("Viewpoint"), sel));
  }
  if (info.category === "relationship" && info.source && info.target) {
    main.append(h("div", { className: "insp-ends" }, refLink(info.source, handlers), h("span", { className: "muted" }, " → "), refLink(info.target, handlers)));
  }
  // Access type, strength, directed, junction type (inspector-relations.ts).
  main.append(...conceptAttributeRows(info, handlers.attribute));
  if (info.category === "element" || info.category === "relationship") main.append(handlers.specialization(info));
  if (info.legend) {
    main.append(h("p", { className: "muted small" }, t("Lists the concept types and specializations shown in the view.")));
  } else if (info.kind === "Note") {
    main.append(h("label", { className: "grow" }, t("Text"), field("textarea", "text", info.text ?? "", handlers.noteText)));
  } else if (info.category === "model") {
    main.append(h("label", { className: "grow" }, t("Purpose"), field("textarea", "purpose", info.purpose ?? "", handlers.purpose)));
  } else if (info.kind !== "Note") {
    main.append(h("label", { className: "grow" }, t("Documentation"), field("textarea", "doc", info.documentation, handlers.documentation)));
  }
  if (info.category === "folder") {
    // Archi: a folder's expression labels the concepts and views below it in the model tree.
    main.append(
      h(
        "label",
        { className: "label-expr" },
        t("Label expression for the items in this folder"),
        field("textarea", "labelExpression", info.label_expression ?? "", handlers.labelExpression, { rows: "2", "aria-label": t("Folder label expression") }),
      ),
    );
  }

  // ── properties table ──
  const props = h("div", { className: "insp-col insp-props" });
  const datalist = h("datalist", { id: "property-keys" }, ...propertyKeys.map((k) => h("option", { value: k })));
  const table = h("table", { className: "props" });
  table.appendChild(h("thead", {}, h("tr", {}, h("th", {}, t("Name")), h("th", {}, t("Value")), h("th", {}))));
  const body = h("tbody");
  info.properties.forEach((p, i) => {
    const up = h("button", { className: "icon-btn", title: t("Move up"), disabled: i === 0 }, "↑");
    up.addEventListener("click", () => handlers.moveProperty(i, i - 1));
    const down = h("button", { className: "icon-btn", title: t("Move down"), disabled: i === info.properties.length - 1 }, "↓");
    down.addEventListener("click", () => handlers.moveProperty(i, i + 1));
    const del = h("button", { className: "icon-btn", title: t("Remove property") }, "✕");
    del.addEventListener("click", () => handlers.removeProperty(i));
    body.appendChild(
      h(
        "tr",
        { dataset: { index: String(i) } },
        h(
          "td",
          {},
          field("input", `key-${i}`, p.key ?? "", (v) => handlers.setKey(i, v), {
            list: "property-keys",
            placeholder: t("(blank)"),
            "aria-label": t("Property name"),
          }),
        ),
        h(
          "td",
          {},
          field("input", `value-${i}`, p.value ?? "", (v) => handlers.setValue(i, v), { "aria-label": t("Property value") }),
        ),
        h("td", { className: "row-actions" }, up, down, del),
      ),
    );
  });
  table.appendChild(body);
  const add = h("button", { className: "add-prop" }, "+ " + t("New property"));
  add.addEventListener("click", () => {
    pendingFocus = `key-${info.properties.length}`;
    handlers.addProperty(null);
  });
  props.append(h("div", { className: "insp-title" }, t("Properties ({n})", { n: info.properties.length })), datalist, table, add);

  // ── model relations + views (concepts only) ──
  const cols: HTMLElement[] = [main, props];
  if (info.category === "element" || info.category === "relationship") {
    const rel = h("div", { className: "insp-col insp-rel" });
    rel.appendChild(h("div", { className: "insp-title" }, t("Model relations ({n})", { n: info.relations.length })));
    const list = h("ul", { className: "rel-list" });
    for (const r of info.relations) {
      const li = h(
        "li",
        {},
        h("span", { className: "muted" }, `${r.direction === "out" ? "→" : "←"} ${label(r.kind)}${r.name ? ` "${r.name}"` : ""} `),
        refLink(r.other, handlers),
      );
      list.appendChild(li);
    }
    rel.appendChild(list);
    rel.appendChild(h("div", { className: "insp-title" }, t("In views ({n})", { n: info.views.length })));
    const views = h("ul", { className: "rel-list" });
    for (const v of info.views) views.appendChild(h("li", {}, refLink(v, handlers)));
    rel.appendChild(views);
    cols.push(rel);
  }
  if (appearance) cols.push(appearanceColumn(appearance, handlers));

  host.replaceChildren(head, h("div", { className: "insp-body" }, ...cols));
  fitIcons(host);

  const focus = pendingFocus ?? keep?.field;
  pendingFocus = null;
  if (focus) {
    const target = host.querySelector<HTMLInputElement>(`[data-field="${focus}"]`);
    if (target) {
      if (keep?.typed != null && keep.field === focus) target.value = keep.typed;
      target.focus();
      if (keep && keep.field === focus && keep.start !== null) target.setSelectionRange(keep.start, keep.end);
    }
  }
}
