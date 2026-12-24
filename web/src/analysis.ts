// Analysis tab (backlog 27): Archi's Navigator (Down/Up tree, pin) and Beam's depth analysis
// (neighbours N1…Nk by direction and type, selectable on the view). The traversal rules live in
// the core (crates/archimate-core/src/analysis.rs, knowledge/archi-internals/analysis.md).

import { t } from "./i18n";
import { elementIcon, fitIcons, label } from "./palette";
import { analysisQuery } from "./query-text";

interface Node {
  id: string;
  name: string;
  kind: string;
  has_children: boolean;
}

interface Reached {
  id: string;
  name: string;
  kind: string;
  depth: number;
  via: string | null;
  from: string | null;
}

export interface AnalysisModel {
  navigatorRoot(id: string, down: boolean): unknown;
  navigator(id: string, down: boolean): unknown;
  neighbourhood(query: unknown): unknown;
}

export interface AnalysisHandlers {
  /** Inspect a concept and select it on the open view (Archi's navigator selection). */
  open(id: string): void;
  /** Select these concepts' figures and connections on the open view. */
  selectOnView(ids: string[]): void;
  /** Put a query into the Query tab and show it. */
  editQuery(query: string): void;
  elementTypes: { kind: string; folder: string }[];
  relationshipTypes: string[];
}

// ── state kept across re-renders ──
let pinned: string | null = null;
let down = true;
/** Expanded navigator paths (ids joined by "/"); reset to the root when the root changes. */
const expanded = new Set<string>();
let lastRoot: string | null = null;
let depth = 2;
let direction: "out" | "in" | "both" = "both";
const relKinds = new Set<string>();
const excluded = new Set<string>();

const isRelationship = (kind: string) => kind.endsWith("Relationship");

function h<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...children: (Node_ | string)[]) {
  const e = document.createElement(tag);
  Object.assign(e, props);
  e.append(...children);
  return e;
}
type Node_ = globalThis.Node;

/** A concept as rows show it: icon and name, a relationship with its type. */
export function conceptLabel(n: { name: string; kind: string }): HTMLElement {
  const span = h("span", { className: "an-concept", title: label(n.kind) });
  if (isRelationship(n.kind)) {
    span.append(h("span", { className: "muted" }, `${label(n.kind)}${n.name ? " " : ""}`), n.name ? `"${n.name}"` : "");
  } else {
    span.append(elementIcon(n.kind), n.name || `(${label(n.kind)})`);
  }
  return span;
}

/** Re-render the tab for `start` (the inspected concept, unless pinned). */
export function renderAnalysis(host: HTMLElement, model: AnalysisModel | null, start: string | null, handlers: AnalysisHandlers) {
  const id = pinned ?? start;
  const root = model && id ? (model.navigatorRoot(id, down) as Node | null) : null;
  if (!model || !root) {
    pinned = null;
    host.replaceChildren(h("p", { className: "hint" }, t("Select an element or relationship to analyse its relations.")));
    return;
  }

  if (lastRoot !== root.id) {
    lastRoot = root.id;
    expanded.clear();
    expanded.add(root.id);
  }

  // ── header: what is analysed, pin ──
  const pin = h("input", { type: "checkbox", checked: pinned !== null });
  pin.dataset.field = "pin";
  pin.addEventListener("change", () => {
    pinned = pin.checked ? root.id : null;
    renderAnalysis(host, model, start, handlers);
  });
  const head = h(
    "div",
    { className: "an-head" },
    h("strong", {}, t("Analysis of") + " "),
    conceptLabel(root),
    h("label", { className: "an-pin", title: t("Keep this concept while selecting others (Archi: Pin to selection)") }, pin, " " + t("Pin")),
  );

  // ── navigator (Archi) ──
  const nav = h("div", { className: "an-col an-nav" });
  const radio = (value: boolean, text: string, tip: string) => {
    const r = h("input", { type: "radio", name: "an-dir", checked: down === value });
    r.addEventListener("change", () => {
      down = value;
      expanded.clear();
      expanded.add(root.id);
      renderAnalysis(host, model, start, handlers);
    });
    return h("label", { title: tip }, r, ` ${text}`);
  };
  nav.append(
    h(
      "div",
      { className: "an-title" },
      t("Navigator") + " ",
      radio(true, t("Down"), t("Show target relations")),
      radio(false, t("Up"), t("Show source relations")),
    ),
  );
  const tree = h("ul", { className: "an-tree" });
  const item = (n: Node, path: string): HTMLLIElement => {
    const li = h("li");
    li.dataset.id = n.id;
    const open = expanded.has(path);
    const toggle = h("button", { className: "an-toggle", disabled: !n.has_children, textContent: n.has_children ? (open ? "▾" : "▸") : "" });
    toggle.setAttribute("aria-label", open ? t("Collapse") : t("Expand"));
    toggle.addEventListener("click", () => {
      if (open) expanded.delete(path);
      else expanded.add(path);
      renderAnalysis(host, model, start, handlers);
    });
    const name = h("button", { className: "an-node" }, conceptLabel(n));
    name.addEventListener("click", () => handlers.open(n.id));
    li.append(toggle, name);
    if (open && n.has_children) {
      const ul = h("ul");
      for (const c of model.navigator(n.id, down) as Node[]) ul.append(item(c, `${path}/${c.id}`));
      li.append(ul);
    }
    return li;
  };
  tree.append(item(root, root.id));
  nav.append(tree);

  // ── depth analysis (Beam) ──
  const dep = h("div", { className: "an-col an-depth" });
  const select = (field: string, options: [string, string][], value: string, set: (v: string) => void) => {
    const s = h("select");
    s.dataset.field = field;
    for (const [v, t] of options) s.add(new Option(t, v, false, v === value));
    s.addEventListener("change", () => {
      set(s.value);
      renderAnalysis(host, model, start, handlers);
    });
    return s;
  };
  const checklist = (title: string, field: string, items: [string, string][], set: Set<string>) => {
    const d = h("details", { className: "an-filter" });
    d.dataset.field = field;
    d.append(h("summary", {}, `${title}${set.size ? ` (${set.size})` : ""}`));
    for (const [v, t] of items) {
      const c = h("input", { type: "checkbox", checked: set.has(v) });
      c.addEventListener("change", () => {
        if (c.checked) set.add(v);
        else set.delete(v);
        renderAnalysis(host, model, start, handlers);
        host.querySelector<HTMLDetailsElement>(`details[data-field="${field}"]`)?.setAttribute("open", "");
      });
      d.append(h("label", {}, c, ` ${t}`));
    }
    return d;
  };
  const result = model.neighbourhood({
    start: [root.id],
    depth,
    direction,
    relationship_kinds: [...relKinds],
    exclude_element_kinds: [...excluded],
  }) as { concepts: Reached[]; relationships: string[] };
  const selectBtn = h("button", { textContent: t("Select on View") });
  selectBtn.addEventListener("click", () => handlers.selectOnView([...result.concepts.map((c) => c.id), ...result.relationships]));
  const queryBtn = h("button", { textContent: t("Edit as Query"), title: t("Write this depth analysis as a query into the Query tab, to see and change it") });
  queryBtn.addEventListener("click", () =>
    handlers.editQuery(
      analysisQuery({ id: root.id, name: root.name || label(root.kind), depth, direction, relationshipKinds: [...relKinds], excludedKinds: [...excluded] }),
    ),
  );
  dep.append(
    h("div", { className: "an-title" }, t("Depth")),
    h(
      "div",
      { className: "an-controls" },
      select(
        "depth",
        [1, 2, 3, 4, 5].map((d) => [String(d), `N${d}`]),
        String(depth),
        (v) => (depth = Number(v)),
      ),
      select(
        "direction",
        [
          ["both", t("Both directions")],
          ["out", t("Outgoing")],
          ["in", t("Incoming")],
        ],
        direction,
        (v) => (direction = v as typeof direction),
      ),
      checklist(
        t("Only relationships"),
        "rel-kinds",
        handlers.relationshipTypes.map((k) => [k, label(k)]),
        relKinds,
      ),
      checklist(
        t("Exclude elements"),
        "exclude",
        handlers.elementTypes.map((et) => [et.kind, label(et.kind)]),
        excluded,
      ),
      selectBtn,
      queryBtn,
    ),
  );
  const levels = h("div", { className: "an-levels" });
  for (let d = 1; d <= depth; d++) {
    const at = result.concepts.filter((c) => c.depth === d);
    if (at.length === 0) continue;
    const ul = h("ul", { className: "an-list" });
    for (const c of at) {
      const row = h("button", { className: "an-node" }, conceptLabel(c));
      row.addEventListener("click", () => handlers.open(c.id));
      const li = h("li", {}, row);
      li.dataset.id = c.id;
      li.dataset.depth = String(d);
      ul.append(li);
    }
    levels.append(h("div", { className: "an-level" }, h("div", { className: "an-level-head" }, `N${d} (${at.length})`), ul));
  }
  if (!levels.childElementCount) levels.append(h("p", { className: "hint" }, t("No related concepts with these settings.")));
  dep.append(levels);

  host.replaceChildren(head, h("div", { className: "an-body" }, nav, dep));
  fitIcons(host);
}
