// Visualiser (backlog 42): the model as a graph, around the selected concept with any depth or the
// whole model, with filters, three layouts, presets, drill down (Archi's Visualiser), hiding and
// pinning nodes, and "Generate View". The graph and the layouts come from the core
// (crates/archimate-core/src/visualiser.rs) as a view, drawn by the normal renderer.

import { t } from "./i18n";
import type { Command, Outcome } from "./commands";
import { renderSvg, type RenderView } from "./render";
import { check, dialog, field, para, pickFiles, showError } from "./exchange";
import { label } from "./palette";
import { showMenu, showMenuBelow, type MenuEntry } from "./menu";

export interface VisSettings {
  /** Around the selected concept, or the whole model. */
  mode: "selection" | "model";
  depth: number;
  unlimited: boolean;
  direction: "both" | "out" | "in";
  layout: "force" | "layers" | "radial";
  viewpoint: string;
  /** Shown element types; empty = all. */
  elementKinds: string[];
  /** Followed relationship types; empty = all. */
  relationshipKinds: string[];
  text: string;
  propertyKey: string;
  propertyValue: string;
  specialization: string;
  passThrough: boolean;
}

export const VIS_DEFAULTS: VisSettings = {
  mode: "selection",
  depth: 1, // Archi's default ("Depth 1")
  unlimited: false,
  direction: "both",
  layout: "force",
  viewpoint: "",
  elementKinds: [],
  relationshipKinds: [],
  text: "",
  propertyKey: "",
  propertyValue: "",
  specialization: "",
  passThrough: true,
};

export interface VisPreset {
  name: string;
  settings: VisSettings;
}

interface VisNode {
  id: string;
  name: string;
  kind: string;
  depth: number;
  fixed: boolean;
}

interface Visual {
  nodes: VisNode[];
  edges: { id: string; kind: string; source: string; target: string }[];
  view: RenderView;
  /** Over the size limit: nothing laid out or drawn. */
  too_large: { nodes: number; edges: number } | null;
}

export interface VisualiserModel {
  visualise(query: unknown): unknown;
  generateView(query: unknown, name: string, viewpoint: string): string;
  specializationNames(): string[];
  propertyKeys(): unknown;
  summary(): unknown;
}

export interface VisualiserHost {
  model: () => VisualiserModel | null;
  /** The concept shown in the properties (the selection elsewhere). */
  inspected: () => string | null;
  /** Show a concept's properties; the visualiser keeps its centre. */
  inspect: (id: string) => void;
  revealInTree: (id: string) => void;
  analyse: (id: string) => void;
  /** Run a command on the open model (Generate View); throws if the core refuses it. */
  dispatch: (command: Command) => Outcome;
  /** A view was generated: open it. */
  viewCreated: (id: string) => void;
  exportImage: (view: RenderView) => void;
  /** Archi's "Copy As Image to Clipboard". */
  copyImage: (view: RenderView) => void;
  openSettings: (section: string) => void;
  imageUrl: (path: string) => string | undefined;
  elementTypes: { kind: string; folder: string }[];
  relationshipTypes: string[];
  viewpoints: { id: string; name: string }[];
}

// ── settings and presets (kept in this browser) ──

const SETTINGS_KEY = "beam.visualiser";
const PRESETS_KEY = "beam.visualiserPresets";

function read<T>(key: string, fallback: T): T {
  try {
    const v = localStorage.getItem(key);
    return v ? (JSON.parse(v) as T) : fallback;
  } catch {
    return fallback;
  }
}

function write(key: string, value: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // private window or blocked storage: kept for this page only
  }
}

const cleanSettings = (s: Partial<VisSettings>): VisSettings => ({ ...VIS_DEFAULTS, ...s });

/**
 * Size limit: above it the graph is counted but not laid out or drawn. Measured in Chromium
 * (release build): about 1 s for 800 elements, 3 s for 3,200; drawing the SVG takes most of it.
 */
export interface VisLimits {
  maxNodes: number;
  maxEdges: number;
}
export const LIMIT_DEFAULTS: VisLimits = { maxNodes: 1000, maxEdges: 3000 };
const LIMITS_KEY = "beam.visualiserLimits";
let limits: VisLimits = { ...LIMIT_DEFAULTS, ...read<Partial<VisLimits>>(LIMITS_KEY, {}) };
/** The query the user chose to draw although it is over the limit. */
let drawAnyway: string | null = null;

let s: VisSettings = cleanSettings(read<Partial<VisSettings>>(SETTINGS_KEY, {}));
let presetMemory: VisPreset[] | null = null;

export function loadPresets(): VisPreset[] {
  return (presetMemory ?? read<VisPreset[]>(PRESETS_KEY, [])).map((p) => ({ name: p.name, settings: cleanSettings(p.settings ?? {}) }));
}

export function savePresets(presets: VisPreset[]) {
  presetMemory = presets;
  write(PRESETS_KEY, presets);
}

/** Shared preset files (docs/DECISIONS.md "Format versions"). */
const PRESET_FORMAT = 1;
const PRESET_KIND = "beam-visualiser-presets";

export function readPresetFile(text: string): VisPreset[] {
  let data: { beamFormat?: unknown; kind?: unknown; presets?: unknown };
  try {
    data = JSON.parse(text) as typeof data;
  } catch {
    data = {};
  }
  if (data.kind !== PRESET_KIND || typeof data.beamFormat !== "number" || !Array.isArray(data.presets))
    throw new Error(t("Not a Beam visualiser preset file."));
  if (data.beamFormat > PRESET_FORMAT)
    throw new Error(
      t("This file was written by a newer Beam (format {format}); this version reads format {supported}.", {
        format: data.beamFormat,
        supported: PRESET_FORMAT,
      }),
    );
  return (data.presets as VisPreset[]).filter((p) => typeof p?.name === "string").map((p) => ({ name: p.name, settings: cleanSettings(p.settings ?? {}) }));
}

function presetFile(presets: VisPreset[]): string {
  return JSON.stringify({ beamFormat: PRESET_FORMAT, kind: PRESET_KIND, presets }, null, 2);
}

// ── state ──

let host: VisualiserHost | null = null;
let root: HTMLElement | null = null;
/** The concept in the centre (after drilling down), the one it started from, and the way back. */
let focus: string | null = null;
/** A set of concepts chosen elsewhere (a query's result, story 23.2), and whether it is what is shown. */
let among: string[] | null = null;
let showAmong = false;
let home: string | null = null;
const back: string[] = [];
/** Keep the centre while other concepts are selected (Archi: Pin). */
let pinned = false;
let selected: string | null = null;
const hidden = new Set<string>();
const fixed = new Map<string, { x: number; y: number }>();
let zoom = 1;
let result: Visual | null = null;
/** Set while the visualiser itself shows a concept's properties (no re-centring). */
let internal = false;

function saveSettings() {
  write(SETTINGS_KEY, s);
}

function query() {
  return {
    start: showAmong ? among! : s.mode === "model" ? [] : focus ? [focus] : [],
    within: showAmong,
    depth: s.unlimited ? 0 : Math.max(1, Math.floor(s.depth) || 1),
    direction: s.direction,
    viewpoint: s.viewpoint,
    relationship_kinds: s.relationshipKinds,
    element_kinds: s.elementKinds,
    text: s.text,
    property_key: s.propertyKey,
    property_value: s.propertyValue,
    specialization: s.specialization,
    pass_through: s.passThrough,
    hidden: [...hidden],
    layout: s.layout,
    fixed: [...fixed].map(([id, p]) => ({ id, x: p.x, y: p.y })),
    max_nodes: limits.maxNodes,
    max_edges: limits.maxEdges,
  };
}

/** The query as sent: without limits if the user chose "Draw Anyway" for exactly this one. */
function limitedQuery() {
  const q = query();
  const key = JSON.stringify({ ...q, max_nodes: 0, max_edges: 0 });
  return key === drawAnyway ? { ...q, max_nodes: 0, max_edges: 0 } : q;
}

/** Back to the defaults: settings, hidden and pinned nodes, the way back (presets stay). */
export function resetVisualiserSettings() {
  s = { ...VIS_DEFAULTS };
  saveSettings();
  hidden.clear();
  fixed.clear();
  back.length = 0;
  drawAnyway = null;
  showAmong = false;
  selected = null;
  zoom = 1;
  focus = home = host?.inspected() ?? null;
  if (root) root.replaceChildren();
  renderVisualiser();
}

/** How many filters narrow the graph (shown on the Filter button). */
function activeFilters(): number {
  return [s.viewpoint, s.elementKinds.length, s.relationshipKinds.length, s.text.trim(), s.propertyKey || s.propertyValue.trim(), s.specialization].filter(
    Boolean,
  ).length;
}

const isShown = () => !!root && !root.hidden;

// ── public entry points (main.ts) ──

export function initVisualiser(el: HTMLElement, h: VisualiserHost) {
  root = el;
  host = h;
}

/** A new model was opened: forget hidden and pinned nodes and the centre. */
export function resetVisualiser() {
  hidden.clear();
  fixed.clear();
  back.length = 0;
  among = null;
  showAmong = false;
  focus = home = selected = null;
  pinned = false;
  result = null;
  if (root) root.replaceChildren();
}

/** The selection elsewhere changed: follow it (Archi: unless pinned). */
export function visualiserFollow(id: string | null, isConcept: boolean) {
  if (internal) {
    internal = false;
    return;
  }
  if (pinned || !id || !isConcept || id === focus) return;
  if (showAmong) {
    // The result stays; what is selected in it is marked.
    focus = home = id;
    selected = id;
    if (isShown()) drawGraph();
    return;
  }
  focus = home = id;
  back.length = 0;
  selected = null;
  if (isShown()) drawGraph();
}

/** Show the visualiser around a concept (context menu "Show in Visualiser"). */
export function visualiseConcept(id: string) {
  leaveAmong();
  s.mode = "selection";
  saveSettings();
  focus = home = id;
  back.length = 0;
  selected = null;
}

/** Show the elements among these concepts and the relationships between them (the Query tab). */
export function visualiseSet(ids: string[]) {
  among = ids;
  showAmong = true;
  selected = null;
  // The mode list gets an entry for it.
  if (root) root.replaceChildren();
}

function leaveAmong() {
  if (!showAmong) return;
  showAmong = false;
  if (root) root.replaceChildren();
}

/** The graph has one concept in its centre. */
const centred = () => s.mode === "selection" && !showAmong;

/** The graph shown, as a view (for copying and printing it); null when there is none. */
export function visualiserView(): RenderView | null {
  return result?.nodes.length ? result.view : null;
}

/** Draw everything (pane shown, model changed). */
export function renderVisualiser() {
  if (!isShown()) return;
  if (!root!.querySelector(".vis-toolbar")) build();
  else drawGraph();
}

/** Keys while the visualiser is shown; true = handled. */
export function visualiserKey(ev: KeyboardEvent): boolean {
  const mod = ev.ctrlKey || ev.metaKey;
  if (mod && (ev.key === "=" || ev.key === "+")) return (setZoom(zoom * 1.25), true);
  if (mod && ev.key === "-") return (setZoom(zoom / 1.25), true);
  if (mod && ev.key === "0") return (setZoom(1), true);
  if (ev.key === "Escape") {
    selected = null;
    drawGraph();
    return true;
  }
  if (ev.key === "Backspace" && ev.altKey) return (goBack(), true);
  return false;
}

// ── controls ──

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...children: (Node | string)[]) {
  const e = document.createElement(tag);
  Object.assign(e, props);
  e.append(...children);
  return e;
}

const button = (text: string, title = "", name = "") => {
  const b = el("button", { type: "button", textContent: text, title });
  if (name) b.dataset.action = name;
  return b;
};

function select(name: string, options: [string, string][], value: string, change: (v: string) => void) {
  const sel = el("select", { name });
  for (const [v, text] of options) sel.add(new Option(text, v, false, v === value));
  sel.addEventListener("change", () => change(sel.value));
  return sel;
}

/** Settings changed: remember them and draw again. */
function changed(rebuild = false) {
  saveSettings();
  if (rebuild) build();
  else drawGraph();
}

const LAYERS: [string, string][] = [
  ["strategy", "Strategy"],
  ["business", "Business"],
  ["application", "Application"],
  ["technology", "Technology & Physical"],
  ["motivation", "Motivation"],
  ["implementation_migration", "Implementation & Migration"],
  ["other", "Other"],
];

const NO_TYPE = "(none)";

/** Checkbox list; `chosen` empty = all. */
function typeChecks(name: string, groups: { title: string; kinds: string[] }[], chosen: string[], set: (kinds: string[]) => void): HTMLElement {
  const all = groups.flatMap((g) => g.kinds);
  const box = el("div", { className: "vis-types" });
  box.dataset.field = name;
  const on = new Set(chosen.length ? chosen.filter((k) => k !== NO_TYPE) : all);
  // Nothing ticked is a list no type matches (empty would mean all).
  const apply = () => set(on.size === all.length ? [] : on.size === 0 ? [NO_TYPE] : all.filter((k) => on.has(k)));
  for (const g of groups) {
    const head = el("input", { type: "checkbox" });
    const update = () => {
      const n = g.kinds.filter((k) => on.has(k)).length;
      head.checked = n === g.kinds.length;
      head.indeterminate = n > 0 && n < g.kinds.length;
    };
    const items = g.kinds.map((k) => {
      const c = el("input", { type: "checkbox", checked: on.has(k), name: `${name}-${k}` });
      c.addEventListener("change", () => {
        if (c.checked) on.add(k);
        else on.delete(k);
        update();
        apply();
      });
      return el("label", { className: "vis-type" }, c, ` ${label(k)}`);
    });
    head.addEventListener("change", () => {
      for (const k of g.kinds) {
        if (head.checked) on.add(k);
        else on.delete(k);
      }
      items.forEach((l, i) => ((l.firstChild as HTMLInputElement).checked = on.has(g.kinds[i])));
      update();
      apply();
    });
    update();
    const d = el("details", {}, el("summary", {}, el("label", {}, head, ` ${g.title}`)), ...items);
    box.append(d);
  }
  const allBtn = button(t("All"));
  allBtn.addEventListener("click", () => {
    set([]);
    build();
  });
  const noneBtn = button(t("None"));
  noneBtn.addEventListener("click", () => {
    set([NO_TYPE]);
    build();
  });
  box.prepend(el("div", { className: "vis-types-buttons" }, allBtn, noneBtn));
  return box;
}

function filterPanel(model: VisualiserModel): HTMLElement {
  const panel = el("aside", { className: "vis-filter" });
  panel.setAttribute("aria-label", t("Filter"));

  // Presets.
  const presets = loadPresets();
  const presetSel = select("preset", [["", t("(choose a preset)")], ...presets.map((p, i): [string, string] => [String(i), p.name])], "", (v) => {
    const p = presets[Number(v)];
    if (!p) return;
    s = { ...cleanSettings(p.settings), mode: s.mode };
    changed(true);
  });
  const savePreset = button(t("Save as Preset…"), t("Keep these settings under a name (Settings ▸ Visualiser)"), "save-preset");
  savePreset.addEventListener("click", async () => {
    const name = el("input", { name: "preset-name", value: "" });
    const ok = await dialog(
      t("Save as Preset"),
      [field(t("Name"), name)],
      [
        { label: t("Cancel"), value: "" },
        { label: t("Save"), value: "ok", primary: true },
      ],
      "vis-preset-dialog",
    );
    const n = name.value.trim();
    if (ok !== "ok" || !n) return;
    const list = loadPresets().filter((p) => p.name !== n);
    list.push({ name: n, settings: { ...s } });
    savePresets(list);
    build();
  });
  panel.append(el("div", { className: "vis-section" }, el("strong", {}, t("Presets")), presetSel, savePreset));

  // Viewpoint.
  const vp = select(
    "viewpoint",
    host!.viewpoints.map((v): [string, string] => [v.id, v.id ? v.name : t("None")]),
    s.viewpoint,
    (v) => {
      s.viewpoint = v;
      changed();
    },
  );
  vp.title = t("Only the element types the viewpoint allows are shown and walked through");
  panel.append(field(t("Viewpoint"), vp));

  // Text, property, specialization.
  let timer = 0;
  const text = el("input", { type: "search", name: "text", value: s.text, placeholder: t("Name, documentation, property value") });
  text.addEventListener("input", () => {
    clearTimeout(timer);
    timer = window.setTimeout(() => {
      s.text = text.value;
      changed();
    }, 200);
  });
  panel.append(field(t("Text"), text));
  const keys = (model.propertyKeys() as string[]) ?? [];
  const key = select("property-key", [["", t("(any)")], ...keys.map((k): [string, string] => [k, k])], s.propertyKey, (v) => {
    s.propertyKey = v;
    changed();
  });
  const value = el("input", { type: "search", name: "property-value", value: s.propertyValue, placeholder: t("Value contains") });
  value.addEventListener("input", () => {
    clearTimeout(timer);
    timer = window.setTimeout(() => {
      s.propertyValue = value.value;
      changed();
    }, 200);
  });
  panel.append(field(t("Property"), key), field(t("Value"), value));
  const specs = model.specializationNames();
  if (specs.length || s.specialization) {
    panel.append(
      field(
        t("Specialization"),
        select(
          "specialization",
          [["", t("(any)")], ...[...new Set([...specs, s.specialization].filter(Boolean))].map((k): [string, string] => [k, k])],
          s.specialization,
          (v) => {
            s.specialization = v;
            changed();
          },
        ),
      ),
    );
  }
  const pass = check(t("Walk through hidden elements"), "pass-through", s.passThrough);
  pass.title = t("Elements the type, text and property filters hide still connect what lies behind them (as in Archi)");
  pass.querySelector("input")!.addEventListener("change", (ev) => {
    s.passThrough = (ev.target as HTMLInputElement).checked;
    changed();
  });
  panel.append(pass);

  // Element and relationship types.
  const groups = LAYERS.map(([folder, title]) => ({ title: t(title), kinds: host!.elementTypes.filter((e) => e.folder === folder).map((e) => e.kind) })).filter(
    (g) => g.kinds.length,
  );
  panel.append(
    el("div", { className: "vis-section" }, el("strong", {}, t("Elements"))),
    typeChecks("element", groups, s.elementKinds, (k) => {
      s.elementKinds = k;
      changed();
    }),
    el("div", { className: "vis-section" }, el("strong", {}, t("Relationships"))),
    typeChecks("relationship", [{ title: t("Relationships"), kinds: host!.relationshipTypes }], s.relationshipKinds, (k) => {
      s.relationshipKinds = k;
      changed();
    }),
  );
  const reset = button(t("Reset Filters"), "", "reset-filters");
  reset.addEventListener("click", () => {
    s = { ...VIS_DEFAULTS, mode: s.mode, depth: s.depth, unlimited: s.unlimited, direction: s.direction, layout: s.layout };
    changed(true);
  });
  panel.append(reset);
  return panel;
}

let filterOpen = read<boolean>("beam.visualiserFilterOpen", true);

/** Build the toolbar, the filter panel and the graph area. */
function build() {
  if (!root || !host) return;
  const model = host.model();
  if (!model) {
    root.replaceChildren(el("p", { className: "hint" }, t("Open an Archi model to start.")));
    return;
  }
  const bar = el("div", { className: "toolbar vis-toolbar" });
  const homeBtn = button("⌂", t("Home: back to where you started"), "home");
  homeBtn.addEventListener("click", goHome);
  const backBtn = button("←", t("Back (Alt+Backspace)"), "back");
  backBtn.addEventListener("click", goBack);
  const pin = el("input", { type: "checkbox", name: "pin", checked: pinned });
  pin.addEventListener("change", () => (pinned = pin.checked));
  const pinLabel = el("label", { className: "vis-check", title: t("Keep this centre while selecting others (Archi: Pin)") }, pin, ` ${t("Pin")}`);
  const mode = select(
    "mode",
    [["selection", t("Around Selection")], ["model", t("Whole Model")], ...(among ? [["among", t("Query Result")] as [string, string]] : [])],
    showAmong ? "among" : s.mode,
    (v) => {
      showAmong = v === "among";
      if (showAmong) return build();
      s.mode = v as VisSettings["mode"];
      changed(true);
    },
  );
  const depth = el("input", {
    type: "number",
    name: "depth",
    min: "1",
    max: "999",
    value: String(s.depth),
    disabled: s.unlimited || !centred(),
    title: t("Relationship steps from the centre"),
  });
  depth.addEventListener("change", () => {
    s.depth = Math.max(1, Math.floor(Number(depth.value)) || 1);
    depth.value = String(s.depth);
    changed();
  });
  const all = el("input", { type: "checkbox", name: "unlimited", checked: s.unlimited, disabled: !centred() });
  all.addEventListener("change", () => {
    s.unlimited = all.checked;
    depth.disabled = all.checked;
    changed();
  });
  const direction = select(
    "direction",
    [
      ["both", t("Both directions")],
      ["out", t("Outgoing")],
      ["in", t("Incoming")],
    ],
    s.direction,
    (v) => {
      s.direction = v as VisSettings["direction"];
      changed();
    },
  );
  direction.disabled = !centred();
  const layout = select(
    "layout",
    [
      ["force", t("Force-directed")],
      ["layers", t("By Layer")],
      ["radial", t("Radial by Depth")],
    ],
    s.layout,
    (v) => {
      s.layout = v as VisSettings["layout"];
      changed();
    },
  );
  layout.title = t("Layout");
  const n = activeFilters();
  const filterBtn = button(n ? t("Filter ({n})", { n }) : t("Filter"), t("Show or hide the filters"), "filter");
  filterBtn.classList.toggle("on", filterOpen);
  filterBtn.addEventListener("click", () => {
    filterOpen = !filterOpen;
    write("beam.visualiserFilterOpen", filterOpen);
    build();
  });
  const zoomOut = button("−", t("Zoom out (Ctrl+-)"), "zoom-out");
  zoomOut.addEventListener("click", () => setZoom(zoom / 1.25));
  const zoomLevel = button(`${Math.round(zoom * 100)}%`, t("Zoom level, fit to window"), "zoom-level");
  zoomLevel.classList.add("vis-zoom-level");
  zoomLevel.addEventListener("click", () =>
    showMenuBelow(zoomLevel, [
      { label: t("Fit"), action: fitZoom },
      ...[0.5, 0.75, 1, 1.5, 2].map((z) => ({ label: `${z * 100}%`, action: () => setZoom(z), checked: Math.abs(zoom - z) < 1e-9 })),
    ]),
  );
  const zoomIn = button("+", t("Zoom in (Ctrl+=)"), "zoom-in");
  zoomIn.addEventListener("click", () => setZoom(zoom * 1.25));
  const generate = button(t("Generate View…"), t("A new view with what is shown here, in this layout"), "generate");
  generate.addEventListener("click", () => void generateView());
  const image = button(t("Export Image…"), "", "export-image");
  image.addEventListener("click", () => result && host!.exportImage(result.view));
  bar.append(
    homeBtn,
    backBtn,
    pinLabel,
    el("span", { className: "sep" }),
    mode,
    el("label", { className: "vis-check" }, t("Depth") + " ", depth),
    el("label", { className: "vis-check", title: t("No depth limit: everything connected") }, all, ` ${t("All")}`),
    direction,
    layout,
    filterBtn,
    el("span", { className: "sep" }),
    zoomOut,
    zoomLevel,
    zoomIn,
    el("span", { className: "sep" }),
    generate,
    image,
  );
  const body = el("div", { className: "vis-body" });
  if (filterOpen) body.append(filterPanel(model));
  const canvas = el("div", { className: "vis-canvas" });
  body.append(canvas);
  const statusLine = el("div", { className: "vis-status" });
  root.replaceChildren(bar, body, statusLine);
  hookCanvas(canvas);
  drawGraph();
}

// ── graph ──

function drawGraph() {
  if (!root || !host || !isShown()) return;
  const model = host.model();
  const canvas = root.querySelector<HTMLElement>(".vis-canvas");
  const statusLine = root.querySelector<HTMLElement>(".vis-status");
  if (!model || !canvas || !statusLine) return build();
  root.querySelector<HTMLButtonElement>('[data-action="back"]')!.disabled = back.length === 0;
  root.querySelector<HTMLButtonElement>('[data-action="home"]')!.disabled = !home || home === focus || !centred();
  const filterBtn = root.querySelector<HTMLButtonElement>('[data-action="filter"]');
  const n = activeFilters();
  if (filterBtn) filterBtn.textContent = n ? t("Filter ({n})", { n }) : t("Filter");
  if (centred() && !focus) {
    result = null;
    canvas.replaceChildren(el("p", { className: "hint" }, t("Select an element in the model tree or on a view, or show the whole model.")));
    statusLine.replaceChildren();
    return;
  }
  result = model.visualise(limitedQuery()) as Visual;
  if (result.too_large) return tooLarge(canvas, statusLine, result.too_large);
  if (result.nodes.length === 0 && (showAmong || centred())) {
    const nothing = showAmong
      ? t("Nothing to show: there is no element among the concepts of the result.")
      : t("Nothing to show: the selected concept is not an element, or the filters hide it.");
    canvas.replaceChildren(el("p", { className: "hint" }, nothing));
    statusLine.replaceChildren();
    return;
  }
  // Pinned positions follow what the core placed (it keeps them inside the drawing).
  for (const v of result.view.nodes) if (fixed.has(v.id)) fixed.set(v.id, { x: v.x, y: v.y });
  const ids = new Set([...result.nodes.map((v) => v.id), ...result.edges.map((e) => e.id)]);
  if (selected && !ids.has(selected)) selected = null;
  const svg = renderSvg(result.view, {
    imageUrl: host.imageUrl,
    selected: new Set(selected ? [selected] : []),
    scale: zoom,
    minWidth: canvas.clientWidth / zoom,
    minHeight: canvas.clientHeight / zoom,
  });
  svg.querySelectorAll(".handle, .bend, .bend-new, .conn-end").forEach((e) => e.remove());
  // Centre and pinned nodes are marked.
  const NS = "http://www.w3.org/2000/svg";
  const drawn = new Map(result.view.nodes.map((r) => [r.id, r]));
  const figures = new Map([...svg.querySelectorAll<SVGGElement>("g.node[data-id]")].map((g) => [g.dataset.id!, g]));
  for (const v of result.nodes) {
    const n = drawn.get(v.id)!;
    const g = figures.get(v.id);
    g?.classList.toggle("vis-start", v.depth === 0 && centred());
    if (v.depth === 0 && centred()) {
      const o = 4 / zoom;
      const r = document.createElementNS(NS, "rect");
      Object.entries({ class: "vis-centre", x: n.x - o, y: n.y - o, width: n.width + 2 * o, height: n.height + 2 * o, rx: 3 }).forEach(([k, val]) =>
        r.setAttribute(k, String(val)),
      );
      svg.appendChild(r);
    }
    if (v.fixed) {
      const p = document.createElementNS(NS, "text");
      p.setAttribute("class", "vis-pin");
      p.setAttribute("x", String(n.x + n.width - 2));
      p.setAttribute("y", String(n.y - 3));
      p.setAttribute("text-anchor", "end");
      p.textContent = "📌";
      const title = document.createElementNS(NS, "title");
      title.textContent = t("Pinned: stays where you put it");
      p.appendChild(title);
      svg.appendChild(p);
    }
  }
  canvas.replaceChildren(svg);
  const centre = result.nodes.find((v) => v.depth === 0 && centred());
  const what = showAmong ? t("Query Result") : s.mode === "model" ? t("Whole Model") : centre?.name || label(centre?.kind ?? "");
  const parts: (Node | string)[] = [`${what} · ${t("Elements")}: ${result.nodes.length} · ${t("Relationships")}: ${result.edges.length}`];
  if (hidden.size) {
    const b = button(t("Show {n} hidden", { n: hidden.size }), "", "show-hidden");
    b.classList.add("link");
    b.addEventListener("click", () => {
      hidden.clear();
      drawGraph();
    });
    parts.push(" · ", b);
  }
  if (fixed.size) {
    const b = button(t("Unpin {n}", { n: fixed.size }), t("Let the layout place them again"), "unpin-all");
    b.classList.add("link");
    b.addEventListener("click", () => {
      fixed.clear();
      drawGraph();
    });
    parts.push(" · ", b);
  }
  statusLine.replaceChildren(...parts);
}

/** Over the limit: say how big, and offer the ways out. */
function tooLarge(canvas: HTMLElement, statusLine: HTMLElement, size: { nodes: number; edges: number }) {
  result = null;
  const anyway = button(t("Draw Anyway"), t("This can take a while and use a lot of memory"), "draw-anyway");
  anyway.addEventListener("click", () => {
    drawAnyway = JSON.stringify({ ...query(), max_nodes: 0, max_edges: 0 });
    canvas.replaceChildren(el("p", { className: "hint" }, t("Drawing {nodes} elements…", { nodes: size.nodes.toLocaleString() })));
    // Let the message show before the page is busy.
    setTimeout(drawGraph, 30);
  });
  const limitsBtn = button(t("Change Limits…"), "", "change-limits");
  limitsBtn.addEventListener("click", () => host!.openSettings("visualiser"));
  const reset = button(t("Reset Visualiser"), t("Back to the defaults: around the selection, depth 1, no filters"), "reset");
  reset.addEventListener("click", resetVisualiserSettings);
  const what = t("Too large to draw: {nodes} elements and {edges} relationships.", { nodes: size.nodes.toLocaleString(), edges: size.edges.toLocaleString() });
  canvas.replaceChildren(
    el(
      "div",
      { className: "vis-too-large" },
      el("p", {}, el("strong", {}, what)),
      para(
        t(
          "The limit is {nodes} elements and {edges} relationships, so that the page stays responsive. Choose a smaller depth, fewer element or relationship types, a viewpoint or a text filter, or start from one element.",
          { nodes: limits.maxNodes.toLocaleString(), edges: limits.maxEdges.toLocaleString() },
        ),
      ),
      el("div", { className: "buttons-row" }, reset, limitsBtn, anyway),
    ),
  );
  statusLine.replaceChildren(what);
}

function setZoom(z: number) {
  zoom = Math.min(4, Math.max(0.1, z));
  const lvl = root?.querySelector<HTMLButtonElement>('[data-action="zoom-level"]');
  if (lvl) lvl.textContent = `${Math.round(zoom * 100)}%`;
  drawGraph();
}

function fitZoom() {
  const canvas = root?.querySelector<HTMLElement>(".vis-canvas");
  if (!canvas || !result || !result.view.nodes.length) return;
  const w = Math.max(...result.view.nodes.map((n) => n.x + n.width)) + 24;
  const h = Math.max(...result.view.nodes.map((n) => n.y + n.height)) + 24;
  setZoom(Math.min(2, canvas.clientWidth / w, canvas.clientHeight / h));
}

function goInto(id: string) {
  if (!centred()) {
    showAmong = false;
    s.mode = "selection";
    saveSettings();
    home = id;
    back.length = 0;
    focus = id;
    selected = null;
    build();
    return;
  }
  if (id === focus) return;
  if (focus) back.push(focus);
  focus = id;
  selected = null;
  drawGraph();
}

function goBack() {
  const prev = back.pop();
  if (!prev) return;
  focus = prev;
  selected = null;
  drawGraph();
}

function goHome() {
  if (!home) return;
  back.length = 0;
  focus = home;
  selected = null;
  drawGraph();
}

function show(id: string) {
  selected = id;
  internal = true;
  host!.inspect(id);
  internal = false;
  drawGraph();
}

function nodeMenu(ev: MouseEvent, id: string) {
  const v = result?.nodes.find((n) => n.id === id);
  if (!v) return;
  const entries: MenuEntry[] = [
    { heading: v.name || label(v.kind) },
    { label: t("Go Into"), action: () => goInto(id), disabled: id === focus && centred() },
    { label: t("Hide"), action: () => (hidden.add(id), fixed.delete(id), drawGraph()), disabled: id === focus && centred() },
    v.fixed ? { label: t("Unpin"), action: () => (fixed.delete(id), drawGraph()) } : { label: t("Pin Here"), action: () => pinAt(id) },
    "-",
    { label: t("Properties"), action: () => show(id) },
    { label: t("Select in Model Tree"), action: () => host!.revealInTree(id) },
    { label: t("Analyse Relations"), action: () => host!.analyse(id) },
  ];
  showMenu(ev.clientX, ev.clientY, null, entries);
}

function backgroundMenu(ev: MouseEvent) {
  showMenu(ev.clientX, ev.clientY, null, [
    { label: t("Show {n} hidden", { n: hidden.size }), action: () => (hidden.clear(), drawGraph()), disabled: hidden.size === 0 },
    { label: t("Unpin {n}", { n: fixed.size }), action: () => (fixed.clear(), drawGraph()), disabled: fixed.size === 0 },
    "-",
    { label: t("Generate View…"), action: () => void generateView(), disabled: !result?.nodes.length },
    { label: t("Export Image…"), action: () => result && host!.exportImage(result.view), disabled: !result?.nodes.length },
    {
      label: t("Copy as Image to Clipboard"),
      action: () => result && host!.copyImage(result.view),
      disabled: !result?.nodes.length,
      hint: "Ctrl+Shift+C",
    },
    "-",
    { label: t("Reset Visualiser"), action: resetVisualiserSettings },
  ]);
}

function pinAt(id: string) {
  const n = result?.view.nodes.find((r) => r.id === id);
  if (!n) return;
  fixed.set(id, { x: n.x, y: n.y });
  drawGraph();
}

function hookCanvas(canvas: HTMLElement) {
  let lastClick = { id: "", time: 0 };
  let drag: { id: string; x: number; y: number; dx: number; dy: number; g: SVGGElement; moved: boolean } | null = null;
  canvas.addEventListener("pointerdown", (ev) => {
    if (ev.button !== 0) return;
    const g = (ev.target as Element).closest<SVGGElement>("g.node[data-id]");
    if (!g) return;
    drag = { id: g.dataset.id!, x: ev.clientX, y: ev.clientY, dx: 0, dy: 0, g, moved: false };
    canvas.setPointerCapture(ev.pointerId);
  });
  canvas.addEventListener("pointermove", (ev) => {
    if (!drag) return;
    drag.dx = (ev.clientX - drag.x) / zoom;
    drag.dy = (ev.clientY - drag.y) / zoom;
    if (!drag.moved && Math.hypot(drag.dx, drag.dy) * zoom < 4) return;
    drag.moved = true;
    drag.g.setAttribute("transform", `translate(${drag.dx} ${drag.dy})`);
    drag.g.classList.add("vis-dragging");
  });
  canvas.addEventListener("pointerup", () => {
    const d = drag;
    drag = null;
    if (!d) return;
    if (!d.moved) {
      // Double-click by hand: the first click redraws the graph, so the browser's dblclick
      // would see two different elements.
      const now = performance.now();
      const double = lastClick.id === d.id && now - lastClick.time < 450;
      lastClick = { id: double ? "" : d.id, time: now };
      return double ? goInto(d.id) : show(d.id);
    }
    // Dropped: the node stays there (pinned), the rest is laid out around it.
    const n = result?.view.nodes.find((r) => r.id === d.id);
    if (!n) return;
    const snap = (v: number) => Math.max(0, Math.round(v / 12) * 12);
    fixed.set(d.id, { x: snap(n.x + d.dx), y: snap(n.y + d.dy) });
    selected = d.id;
    drawGraph();
  });
  canvas.addEventListener("click", (ev) => {
    const target = ev.target as Element;
    if (target.closest("g.node")) return;
    const hit = target.closest<SVGElement>(".conn-hit[data-id]");
    if (hit) return show(hit.dataset.id!);
    if (selected) {
      selected = null;
      drawGraph();
    }
  });
  canvas.addEventListener("contextmenu", (ev) => {
    ev.preventDefault();
    const g = (ev.target as Element).closest<SVGGElement>("g.node[data-id]");
    if (g) nodeMenu(ev, g.dataset.id!);
    else backgroundMenu(ev);
  });
  canvas.addEventListener(
    "wheel",
    (ev) => {
      if (!(ev.ctrlKey || ev.metaKey)) return;
      ev.preventDefault();
      setZoom(ev.deltaY < 0 ? zoom * 1.1 : zoom / 1.1);
    },
    { passive: false },
  );
}

async function generateView() {
  if (!host || !result || !result.nodes.length) return;
  const model = host.model();
  if (!model) return;
  const centre = result.nodes.find((v) => v.depth === 0);
  const what = showAmong
    ? t("Query Result")
    : s.mode === "model"
      ? (model.summary() as { name: string }).name || t("Model")
      : centre?.name || label(centre?.kind ?? "");
  // Archi's Generate View dialog: name ("Generated View for …") and viewpoint.
  const name = el("input", { name: "view-name", value: t("Generated View for {name}", { name: what }) });
  const vp = select(
    "view-viewpoint",
    host.viewpoints.map((v): [string, string] => [v.id, v.id ? v.name : t("None")]),
    s.viewpoint,
    () => {},
  );
  const ok = await dialog(
    t("Generate View"),
    [
      para(
        t("A new view with the {elements} elements and {relationships} relationships shown here, in this layout.", {
          elements: result.nodes.length,
          relationships: result.edges.length,
        }),
      ),
      field(t("Name"), name),
      field(t("Viewpoint"), vp),
    ],
    [
      { label: t("Cancel"), value: "" },
      { label: t("Generate"), value: "ok", primary: true },
    ],
    "vis-generate-dialog",
  );
  if (ok !== "ok") return;
  try {
    const id = host.dispatch({ type: "generateView", query: limitedQuery(), name: name.value.trim(), viewpoint: vp.value }) as string;
    host.viewCreated(id);
  } catch (e) {
    await showError(t("Generate View"), e);
  }
}

// ── Settings ▸ Visualiser ──

export function renderVisualiserSettings(rootEl: HTMLElement) {
  const draw = () => {
    const presets = loadPresets();
    const limit = (name: keyof VisLimits, text: string) => {
      const input = el("input", { type: "number", name, min: "10", step: "100", value: String(limits[name]) });
      input.addEventListener("change", () => {
        const v = Math.floor(Number(input.value));
        limits = { ...limits, [name]: Number.isFinite(v) && v >= 10 ? v : LIMIT_DEFAULTS[name] };
        input.value = String(limits[name]);
        write(LIMITS_KEY, limits);
        drawAnyway = null;
      });
      return field(text, input);
    };
    const reset = button(t("Reset Visualiser"), t("Back to the defaults: around the selection, depth 1, no filters"), "reset-visualiser");
    reset.addEventListener("click", () => {
      resetVisualiserSettings();
      limits = { ...LIMIT_DEFAULTS };
      write(LIMITS_KEY, limits);
      draw();
    });
    rootEl.replaceChildren(
      el("h4", {}, t("Size limit")),
      para(
        t(
          "Bigger graphs are counted but not drawn, so that the page stays responsive (in Chrome about one second per 1,000 elements). The visualiser then offers to draw anyway.",
        ),
      ),
      limit("maxNodes", t("Maximum elements")),
      limit("maxEdges", t("Maximum relationships")),
      el("div", { className: "buttons-row" }, reset),
      el("h4", {}, t("Presets")),
    );
    rootEl.append(
      para(
        t(
          "A preset keeps the visualiser's depth, direction, layout and filters under a name. Save one from the visualiser's filter panel. Presets are kept in this browser.",
        ),
      ),
    );
    const list = el("ul", { className: "vis-preset-list" });
    presets.forEach((p, i) => {
      const name = el("input", { value: p.name, name: `preset-${i}` });
      name.addEventListener("change", () => {
        const n = name.value.trim();
        if (!n) return draw();
        presets[i] = { ...p, name: n };
        savePresets(presets);
      });
      const del = button(t("Delete"));
      del.addEventListener("click", () => {
        presets.splice(i, 1);
        savePresets(presets);
        draw();
      });
      list.append(el("li", {}, name, del));
    });
    if (!presets.length) list.append(el("li", { className: "hint" }, t("No presets yet.")));
    const save = button(t("Save to File…"), t("Share presets with others: a JSON file"));
    save.disabled = !presets.length;
    save.addEventListener("click", () => {
      const blob = new Blob([presetFile(presets)], { type: "application/json" });
      const a = Object.assign(document.createElement("a"), { href: URL.createObjectURL(blob), download: "beam-visualiser-presets.json" });
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 1000);
    });
    const load = button(t("Load from File…"));
    load.addEventListener("click", async () => {
      const [file] = await pickFiles(".json,application/json");
      if (!file) return;
      try {
        const merged = loadPresets();
        for (const p of readPresetFile(await file.text())) {
          const at = merged.findIndex((x) => x.name === p.name);
          if (at >= 0) merged[at] = p;
          else merged.push(p);
        }
        savePresets(merged);
        draw();
      } catch (e) {
        await showError(t("Load from File…"), e);
      }
    });
    rootEl.append(list, el("div", { className: "buttons-row" }, save, load));
  };
  draw();
}
