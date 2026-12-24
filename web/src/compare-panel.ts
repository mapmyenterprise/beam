// Compare tab (story 59): the open model against a file or an earlier state of itself. The changes as a
// tree by folder and view, a filter, the fields of the selected object with the value before and
// after, and the views side by side (compare-views.ts, a tab of the editor area). The core compares
// (crates/archimate-core/src/compare.rs); what needs no page is in compare-rows.ts.
//
// The other model is a WASM model of its own: it is freed when the comparison is closed or replaced
// and when another model is opened. The open model is only read. A result is never made again by
// itself: after a change to the model it is marked as out of date.

import {
  buildRows,
  CHANGES,
  diffLines,
  keyOf,
  noFilter,
  placesOf,
  SIGNS,
  stateOf,
  tableRows,
  type CompareTexts,
  type ObjectGroup,
  type Row,
  type Rows,
} from "./compare-rows";
import { CompareViews, type ViewSide } from "./compare-views";
import type { ComparedField } from "./generated/ComparedField";
import type { ComparedKind } from "./generated/ComparedKind";
import type { Comparison } from "./generated/Comparison";
import type { FieldDifference } from "./generated/FieldDifference";
import type { ObjectChange } from "./generated/ObjectChange";
import type { ObjectChangeKind } from "./generated/ObjectChangeKind";
import { lang, t } from "./i18n";
import { elementIcon, fitIcons, label } from "./palette";
import { ArchiModel } from "./pkg/archimate";
import { fillViewport, RowChunks } from "./row-chunks";
import { imageUrls } from "./session";

export interface CompareHost {
  /** Run `f` on the open model, which it does not change; throws without one. */
  read<T>(f: (model: ArchiModel) => T): T;
  model(): ArchiModel | null;
  fileName(): string;
  /** The open model follows one on a server. */
  shared(): boolean;
  imageUrl: (path: string) => string | undefined;
  /** Inspect an object and select it on the open view and in the tree; false: it is not in the open model. */
  open(change: ObjectChange): boolean;
  openView(id: string): boolean;
  viewpointName(id: string): string;
  pickFile(accept: string): Promise<File | undefined>;
  /** Show the Compare tab, and the editor tab with the views. */
  showTab(): void;
  showViews(): void;
  closeViews(): void;
  viewsShown(): boolean;
  csv(headers: string[], rows: string[][]): Uint8Array;
  download(suffix: string, content: Uint8Array, type: string): void;
}

/** What the open model is compared with. */
type Source = { file: File } | { version: number };

interface Other {
  model: ArchiModel;
  label: string;
  /** Made when a view of it is drawn first. */
  images: Map<string, string> | null;
}

/** Larger files are not read: the browser's memory for the core ends at 4 GB. */
const MAX_FILE = 300_000_000;
/** Up to this many rows are drawn at once. */
const WHOLE_LIST = 200;
/** Characters of a value drawn. */
const TEXT_PART = 20_000;

const FIELD: Record<ComparedField, string> = {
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
const LISTS: Record<string, string> = {
  folders: t("of the folders"),
  contents: t("of the contents"),
  figures: t("of the figures, from back to front"),
  connections: t("of the connections"),
  properties: t("of the properties"),
  incoming: t("of the incoming connections"),
};

const CHANGE: Record<ObjectChangeKind, string> = { added: t("Added"), removed: t("Removed"), changed: t("Changed"), moved: t("Moved") };

const OBJECT: Record<ComparedKind, string> = {
  model: t("Model"),
  folder: t("Folder"),
  element: t("Element"),
  relationship: t("Relationship"),
  view: t("View"),
  figure: t("Figure"),
  connection: t("Connection"),
  other: t("Other content"),
};

const OBJECTS: Record<ComparedKind, string> = {
  model: t("Model"),
  folder: t("Folders"),
  element: t("Elements"),
  relationship: t("Relationships"),
  view: t("Views"),
  figure: t("Figures"),
  connection: t("Connections"),
  other: t("Other content"),
};

const GROUPS: [ObjectGroup | "", string][] = [
  ["", t("All objects")],
  ["elements", t("Elements")],
  ["relationships", t("Relationships")],
  ["views", t("Views and what is on them")],
  ["structure", t("Model and folders")],
];

/** Stored values of Access relationships (IAccessRelationship). */
const ACCESS: Record<string, string> = { "0": t("Write"), "1": t("Read"), "2": t("Access"), "3": t("Read/Write") };

function h<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...children: (Node | string)[]) {
  const e = document.createElement(tag);
  Object.assign(e, props);
  e.append(...children);
  return e;
}

function button(text: string, action: string, run: () => void, title = "") {
  const b = h("button", { type: "button", textContent: text, title });
  b.dataset.action = action;
  b.addEventListener("click", run);
  return b;
}

/** Let the page paint what was just changed. */
const painted = () =>
  new Promise<void>((resolve) => {
    // No frame comes while the window is hidden.
    const timer = setTimeout(resolve, 100);
    requestAnimationFrame(() => {
      clearTimeout(timer);
      setTimeout(resolve);
    });
  });

const count = (n: number) => n.toLocaleString(lang);
const seed = () => crypto.getRandomValues(new BigUint64Array(1))[0];

/** The type of a figure or connection that shows no concept in words. */
const typeName = (kind: string) =>
  ({ DiagramModelConnection: t("Connection"), DiagramModelReference: t("View reference"), DiagramModelImage: t("Image") })[kind] ?? label(kind);

const fieldName = (f: FieldDifference) => (f.field === "order" ? `${FIELD.order} ${LISTS[f.key ?? ""] ?? ""}` : FIELD[f.field] + (f.key ? ` ${f.key}` : ""));

/** A `.archimate` file (XML or ZIP) or an Open Exchange file as a model. */
async function readModel(file: File): Promise<ArchiModel> {
  if (file.size > MAX_FILE) throw new Error(t("the file is too large ({n} MB)", { n: count(Math.round(file.size / 1e6)) }));
  const bytes = new Uint8Array(await file.arrayBuffer());
  const head = new TextDecoder().decode(bytes.subarray(0, 4096));
  if (/xmlns(:\w+)?="http:\/\/www\.opengroup\.org\/xsd\/archimate\//.test(head)) return ArchiModel.fromOef(new TextDecoder().decode(bytes), seed());
  return ArchiModel.fromBytes(bytes, seed());
}

export interface ComparePanel {
  /** Ask for a file and compare the open model with it. */
  compareWithFile(): Promise<void>;
  /** Compare the open model with its state after version `n`. */
  compareWithVersion(n: number): Promise<void>;
  /** The model changed: the result may be out of date. */
  modelChanged(): void;
  /** Another model was opened: nothing of the old comparison is left. */
  reset(): void;
  /** The tab was shown: rows were not drawn while it was hidden. */
  shown(): void;
  views: CompareViews;
}

export function initComparePanel(root: HTMLElement, viewsRoot: HTMLElement, host: CompareHost): ComparePanel {
  let other: Other | null = null;
  /** The other model is the state before, the open one is now; false after a swap. */
  let otherFirst = true;
  let result: Comparison | null = null;
  /** List the changes also of two different models. */
  let anyway = false;
  let outdated = false;
  let running = false;
  /** Counts the models opened, so that a file read for one is not compared with the next. */
  let opened = 0;
  let ms = 0;
  let filter = noFilter();
  let closed = new Set<string>();
  let tree: Rows = { rows: [], shown: [], tally: { added: 0, removed: 0, changed: 0, moved: 0 } };
  let selected: string | null = null;
  let list: RowChunks | null = null;

  // ── the page ──

  const fileBtn = button(t("Compare with File…"), "compare-file", () => void compareWithFile(), t("Another .archimate file or an Open Exchange file"));
  const openedBtn = button(
    t("Since Opened"),
    "compare-opened",
    () => void since("opened"),
    t("What changed since the model was opened, or since the oldest state the history still has"),
  );
  const savedBtn = button(t("Since Last Save"), "compare-saved", () => void since("saved"), t("What changed since the model was last saved as a file"));
  const status = h("span", { className: "q-status" });
  status.setAttribute("role", "status");
  const exportBtn = button(t("Export CSV…"), "export", exportCsv, t("The changes shown as a table, one row per field"));
  const closeBtn = button(t("Close Comparison"), "close", () => close());
  const error = h("div", { className: "q-error", hidden: true });
  error.setAttribute("role", "alert");
  const sides = h("div", { className: "cmp-sides" });
  const notes = h("div", { className: "q-notes" });
  const summary = h("div", { className: "cmp-summary" });
  const bar = h("div", { className: "cmp-filter", role: "group", ariaLabel: t("Filter changes") });
  const rowsEl = h("div", { className: "cmp-list", tabIndex: 0 });
  rowsEl.setAttribute("role", "tree");
  rowsEl.setAttribute("aria-label", t("Changes"));
  const detail = h("div", { className: "cmp-detail", tabIndex: 0 });
  detail.setAttribute("role", "region");
  detail.setAttribute("aria-label", t("Selected change"));
  const body = h("div", { className: "cmp-body" }, rowsEl, detail);
  const intro = h(
    "p",
    { className: "cmp-intro" },
    t(
      "Compare the open model with a file or with an earlier state of itself. Nothing in the model changes. The History tab compares with the state after any change.",
    ),
  );
  root.replaceChildren(
    h("div", { className: "cmp-head" }, fileBtn, openedBtn, savedBtn, status, h("span", { className: "q-actions" }, exportBtn, closeBtn)),
    error,
    h("div", { className: "cmp-info" }, sides, summary),
    notes,
    bar,
    body,
    intro,
  );

  // The keys belong to the list and the fields here: Delete must not reach the figures selected on the view.
  root.addEventListener("keydown", (ev) => {
    const mod = ev.ctrlKey || ev.metaKey;
    if ((!mod && !/^F\d/.test(ev.key) && ev.key !== " ") || (mod && ev.key.toLowerCase() === "c" && !getSelection()?.isCollapsed)) ev.stopPropagation();
  });
  rowsEl.addEventListener("scroll", fill);
  new ResizeObserver(fill).observe(rowsEl);
  function fill() {
    const l = list;
    if (l) fillViewport(rowsEl, () => [l], false);
  }

  const views = new CompareViews(viewsRoot, {
    result: () => result,
    side: viewSide,
    label: (before) => (before === otherFirst ? (other?.label ?? "") : `${host.fileName()} ${t("(open model)")}`),
    outdated: () => outdated,
    describe,
    pick: (key) => selectKey(key, true),
  });

  /** One of the two models as the views need it. */
  function viewSide(before: boolean): ViewSide | null {
    if (before !== otherFirst) {
      const model = host.model();
      return model && { model, imageUrl: host.imageUrl };
    }
    if (!other) return null;
    const o = other;
    return { model: o.model, imageUrl: (path) => (o.images ??= imageUrls(o.model)).get(path) };
  }

  // ── comparing ──

  /** Give the other model's memory back. */
  function drop(o: Other | null) {
    if (!o) return;
    for (const url of o.images?.values() ?? []) URL.revokeObjectURL(url);
    try {
      o.model.free();
    } catch {
      // After a failure inside the core nothing can be given back.
    }
  }

  function showError(text: string) {
    error.hidden = !text;
    error.textContent = text;
  }

  async function compareWithFile() {
    if (!host.model()) return;
    const file = await host.pickFile(".archimate,.xml");
    if (file) await start({ file });
  }

  function since(what: "opened" | "saved") {
    const model = host.model();
    if (!model) {
      status.textContent = t("Open a model first");
      return;
    }
    const version = what === "opened" ? model.firstVersion() : model.savedVersion();
    if (version === undefined) return showError(t("The state last saved is not known any more: the history of this model does not reach back to it."));
    return start({ version });
  }

  /** Get the other model, compare, and only then let the comparison before go. */
  async function start(source: Source) {
    if (running || !host.model()) return;
    host.showTab();
    const model = opened;
    let next: Other | null = null;
    const name = "file" in source ? source.file.name : t("version {n}", { n: source.version });
    await busy(async () => {
      try {
        const read = "file" in source ? await readModel(source.file) : host.read((m) => m.modelAt(source.version));
        if (model !== opened) return read?.free();
        if (!read)
          return showError(
            t("The state after version {n} is not available any more: the history of this model does not reach back to it.", {
              n: (source as { version: number }).version,
            }),
          );
        next = { model: read, label: "file" in source ? name : versionLabel(source.version), images: null };
        const [before, wasFirst, wasAnyway] = [other, otherFirst, anyway];
        [other, otherFirst, anyway] = [next, true, false];
        try {
          run();
        } catch (e) {
          [other, otherFirst, anyway] = [before, wasFirst, wasAnyway];
          throw e;
        }
        drop(before);
        next = null;
        filter = noFilter();
        closed = new Set();
        selected = null;
        draw();
        selectKey(firstKey(), false);
      } catch (e) {
        drop(next);
        const reason =
          e instanceof WebAssembly.RuntimeError || e instanceof RangeError ? t("it is too large or damaged") : e instanceof Error ? e.message : String(e);
        showError(t("“{name}” could not be compared: {reason}", { name, reason }));
      }
    });
  }

  function versionLabel(n: number): string {
    const model = host.model();
    if (n === 0 && !host.shared()) return t("the model as it was opened");
    if (model && n === model.savedVersion() && !host.shared()) return t("the model as last saved (version {n})", { n });
    if (model && n === model.firstVersion()) return t("the oldest state kept (version {n})", { n });
    return t("the model after version {n}", { n });
  }

  /** Compare the two models as they are now. */
  function run() {
    const at = performance.now();
    const o = other!.model;
    const text = host.read((now) => (otherFirst ? ArchiModel.compare(o, now, anyway) : ArchiModel.compare(now, o, anyway)));
    result = JSON.parse(text) as Comparison;
    ms = performance.now() - at;
    outdated = false;
  }

  /** The same two models again, with what `change` sets; the selection stays. */
  async function again(change: () => void = () => {}) {
    if (running || !other) return;
    const model = opened;
    await busy(() => {
      if (model !== opened) return;
      const was = [otherFirst, anyway];
      try {
        change();
        run();
        draw();
        selectKey(selected && tree.rows.some((r) => r.key === selected) ? selected : firstKey(), false);
      } catch (e) {
        [otherFirst, anyway] = was;
        showError(e instanceof Error ? e.message : String(e));
      }
    });
  }

  async function busy(work: () => Promise<void> | void) {
    running = true;
    showError("");
    root.setAttribute("aria-busy", "true");
    status.classList.add("busy");
    status.textContent = t("Comparing…");
    try {
      await painted();
      await work();
    } finally {
      running = false;
      root.removeAttribute("aria-busy");
      status.classList.remove("busy");
      drawHead();
    }
  }

  function close() {
    drop(other);
    other = null;
    result = null;
    outdated = false;
    selected = null;
    showError("");
    host.closeViews();
    draw();
  }

  // ── drawing ──

  function draw() {
    drawHead();
    drawNotes();
    drawSummary();
    drawTree();
    drawDetail();
    views.refresh();
  }

  function drawHead() {
    const on = !!result;
    savedBtn.hidden = host.shared();
    for (const b of [fileBtn, openedBtn, savedBtn]) b.disabled = running || !host.model();
    exportBtn.hidden = !result?.changes.length;
    closeBtn.hidden = intro.hidden = !on;
    intro.hidden = on;
    sides.hidden = !on;
    if (!result) {
      status.textContent = "";
      return;
    }
    const n = result.changes.length;
    const time = ms < 1000 ? `${Math.max(1, Math.round(ms))} ms` : `${(ms / 1000).toFixed(1)} s`;
    status.textContent = n === 1 ? t("1 difference, {time}", { time }) : n ? t("{n} differences, {time}", { n: count(n), time }) : "";
    const side = (before: boolean) => {
      const open = before !== otherFirst;
      const text = open ? host.fileName() : other!.label;
      return h(
        "span",
        { className: "cmp-side" },
        h("strong", {}, before ? t("Before:") : t("Now:")),
        ` ${text}`,
        ...(open ? [h("span", { className: "muted" }, ` ${t("(open model)")}`)] : []),
      );
    };
    const swap = button(`⇄ ${t("Swap")}`, "swap", () => void again(() => (otherFirst = !otherFirst)), t("Take the other one as the state before"));
    swap.disabled = running;
    sides.replaceChildren(side(true), h("span", { className: "muted" }, "→"), side(false), swap);
  }

  function drawNotes() {
    notes.replaceChildren();
    if (!result) return;
    if (outdated) {
      const b = button(t("Compare Again"), "again", () => void again());
      notes.append(h("div", { className: "q-note outdated" }, t("The model has changed since; this comparison may be out of date.") + " ", b));
    }
    const size = (m: Comparison["before"]) => m.elements + m.relationships + m.views;
    if (!result.related) {
      const text = t("These are two different models: {n} of their elements, relationships and views are in both ({before} before, {after} now).", {
        n: count(result.shared),
        before: count(size(result.before)),
        after: count(size(result.after)),
      });
      const note = h("div", { className: "q-note unrelated" }, text + " ");
      if (!anyway) note.append(button(t("List Everything Anyway"), "anyway", () => void again(() => (anyway = true))));
      notes.append(note);
    } else if (!result.changes.length) notes.append(h("div", { className: "cmp-equal" }, `✓ ${t("No differences.")}`));
  }

  /** Per sort of object what came, went and changed, with signs; in words for screen readers. */
  function drawSummary() {
    summary.replaceChildren();
    summary.hidden = !result?.counts.length;
    for (const n of result?.counts ?? []) {
      const parts = CHANGES.filter((c) => n[c]).map((c) => {
        const e = h("span", { className: `cmp-count ${c}`, title: CHANGE[c] }, `${SIGNS[c]}${count(n[c])}`);
        e.setAttribute("aria-label", `${CHANGE[c]}: ${n[c]}`);
        e.setAttribute("role", "img");
        return e;
      });
      const item = h("span", { className: "cmp-kind" }, OBJECTS[n.object], ...parts);
      item.dataset.object = n.object;
      if (n.looksOnly) item.append(h("span", { className: "muted" }, t("({n} layout only)", { n: count(n.looksOnly) })));
      summary.append(item);
    }
  }

  function drawFilter() {
    bar.hidden = body.hidden = !result?.changes.length;
    // Drawn once per comparison; afterwards only its numbers change, so the text field keeps the focus.
    if (!bar.childElementCount) {
      for (const c of CHANGES) {
        const b = button("", "", () => {
          if (!filter.off.delete(c)) filter.off.add(c);
          drawTree();
        });
        b.dataset.change = c;
        bar.append(b);
      }
      const group = h("select", { title: t("Kind of object") });
      group.setAttribute("aria-label", t("Kind of object"));
      group.dataset.field = "group";
      for (const [value, text] of GROUPS) group.add(new Option(text, value));
      group.addEventListener("change", () => {
        filter.group = group.value as ObjectGroup | "";
        drawTree();
      });
      const layout = h("input", { type: "checkbox" });
      layout.dataset.field = "hide-layout";
      layout.addEventListener("change", () => {
        filter.hideLayout = layout.checked;
        drawTree();
      });
      const search = h("input", { type: "search", placeholder: t("Search names…") });
      search.setAttribute("aria-label", t("Search names…"));
      search.dataset.field = "text";
      search.addEventListener("input", () => {
        filter.text = search.value;
        drawTree();
      });
      const layoutLabel = h("label", { title: t("Hide moved and resized figures, bendpoints, colours and orders") }, layout, ` ${t("Hide layout changes")}`);
      bar.append(group, layoutLabel, search);
    }
    for (const b of bar.querySelectorAll<HTMLElement>("[data-change]")) {
      const c = b.dataset.change as ObjectChangeKind;
      b.setAttribute("aria-pressed", String(!filter.off.has(c)));
      b.replaceChildren(
        h("span", { className: `cmp-sign ${c}`, ariaHidden: "true" }, SIGNS[c]),
        ` ${CHANGE[c]} `,
        h("span", { className: "n" }, count(tree.tally[c])),
      );
    }
    bar.querySelector<HTMLSelectElement>('[data-field="group"]')!.value = filter.group;
    bar.querySelector<HTMLInputElement>('[data-field="hide-layout"]')!.checked = filter.hideLayout;
    const search = bar.querySelector<HTMLInputElement>('[data-field="text"]')!;
    if (search.value !== filter.text) search.value = filter.text;
  }

  function drawTree() {
    const top = rowsEl.scrollTop;
    rowsEl.replaceChildren();
    list = null;
    if (result) tree = buildRows(result, filter, closed);
    else tree = { rows: [], shown: [], tally: { added: 0, removed: 0, changed: 0, moved: 0 } };
    drawFilter();
    if (!result?.changes.length) return;
    if (!tree.rows.length) rowsEl.append(h("p", { className: "cmp-none" }, t("No change matches the filter.")));
    const holder = h("div");
    holder.setAttribute("role", "presentation");
    rowsEl.append(holder);
    list = new RowChunks(
      holder,
      { make: (from, to) => tree.rows.slice(from, to).map((row, i) => rowOf(row, from + i)), height: () => 23, drawn: (drawn) => fitIcons(...drawn) },
      tree.rows.length,
      tree.rows.length <= WHOLE_LIST,
    );
    rowsEl.scrollTop = top;
    fill();
    markSelected();
  }

  function sign(change: ObjectChangeKind | null): HTMLElement {
    // A folder or view that only holds changes has no sign of its own.
    const e = h("span", { className: `cmp-sign ${change ?? "none"}`, title: change ? CHANGE[change] : "" }, change ? SIGNS[change] : "");
    e.setAttribute("aria-hidden", "true");
    return e;
  }

  /** An object's name as text: "Customer", "(Junction)", "Serving: Order Service → Place Order". */
  function nameOf(c: ObjectChange): string {
    const s = stateOf(c);
    if (c.object === "relationship" || c.object === "connection") {
      const kind = s.kind ? typeName(s.kind) : OBJECT[c.object];
      return `${kind}${s.name ? ` “${s.name}”` : ""}${s.ends ? `: ${s.ends[0]} → ${s.ends[1]}` : ""}`;
    }
    return s.name || (s.kind && c.object !== "folder" ? `(${typeName(s.kind)})` : t("(unnamed)"));
  }

  const isConcept = (c: ObjectChange) => {
    const kind = stateOf(c).kind;
    return (c.object === "element" || c.object === "figure") && !!kind && kind !== "DiagramModelReference" && kind !== "DiagramModelImage";
  };

  /** What differs, in a few words: the fields of a changed object. */
  function what(c: ObjectChange): string {
    if (c.change === "added" || c.change === "removed") return "";
    const names = [...new Set(c.fields.map(fieldName))];
    return names.slice(0, 3).join(", ") + (names.length > 3 ? ", …" : "");
  }

  function describe(c: ObjectChange): string {
    const more = what(c);
    return `${CHANGE[c.change]}: ${nameOf(c)}${more ? ` (${more})` : ""}`;
  }

  function rowOf(row: Row, i: number): HTMLElement {
    const c = row.change;
    const el = h(
      "div",
      { className: "cmp-row", id: `cmp-row-${i}` },
      ...(row.type === "object" ? [h("span", { className: "cmp-toggle" })] : [toggle(row)]),
      sign(c?.change ?? null),
    );
    el.setAttribute("role", "treeitem");
    el.setAttribute("aria-level", String(row.level));
    el.setAttribute("aria-selected", String(row.key === selected));
    if (row.type !== "object") el.setAttribute("aria-expanded", String(row.open));
    el.classList.toggle("selected", row.key === selected);
    el.style.paddingLeft = `${(row.level - 1) * 14 + 4}px`;
    el.dataset.key = row.key;
    if (c) el.dataset.change = c.change;
    const more = c ? what(c) : "";
    if (row.type === "object") {
      const name = nameOf(row.change);
      if (isConcept(row.change)) el.append(elementIcon(stateOf(row.change).kind!));
      el.append(h("span", { className: "cmp-name", title: name }, name));
      if (row.change.object === "other" || row.change.object === "model") el.append(h("span", { className: "muted" }, OBJECT[row.change.object]));
    } else {
      const name = (row.type === "folder" ? row.folder.name : row.view.name) || (row.type === "folder" ? t("(unnamed)") : t("(unnamed view)"));
      el.append(h("span", { className: `cmp-name ${row.type}`, title: name }, name));
      if (row.count) el.append(h("span", { className: "cmp-n" }, count(row.count)));
      else if (row.type === "view" && !(row.view.inBefore && row.view.inAfter)) el.append(h("span", { className: "muted" }, contents(row.view)));
    }
    if (more) el.append(h("span", { className: "cmp-what muted", title: more }, more));
    const kind = row.type === "folder" ? OBJECT.folder : row.type === "view" ? OBJECT.view : OBJECT[row.change.object];
    const spoken = c ? describe(c) : (el.querySelector(".cmp-name")!.textContent ?? "");
    el.setAttribute("aria-label", `${kind}, ${spoken}${row.type !== "object" && row.count ? `, ${count(row.count)}` : ""}`);
    return el;
  }

  /** What a view that is new or gone as a whole has on it. */
  const contents = (v: { added: number; removed: number }) => {
    const n = v.added + v.removed;
    return n === 1 ? t("1 figure or connection") : t("{n} figures and connections", { n: count(n) });
  };

  function toggle(row: Row & { open: boolean }): HTMLElement {
    const e = h("span", { className: "cmp-toggle" }, row.open ? "▾" : "▸");
    e.dataset.toggle = row.key;
    return e;
  }

  function setOpen(key: string, open: boolean) {
    if (open) closed.delete(key);
    else closed.add(key);
    drawTree();
  }

  // ── selecting ──

  const firstKey = () => tree.rows.find((r) => r.change)?.key ?? tree.rows[0]?.key ?? null;
  const indexOf = (key: string | null) => (key === null ? -1 : tree.rows.findIndex((r) => r.key === key));

  function markSelected() {
    for (const el of rowsEl.querySelectorAll<HTMLElement>(".cmp-row")) {
      const on = el.dataset.key === selected;
      el.classList.toggle("selected", on);
      el.setAttribute("aria-selected", String(on));
    }
    const i = indexOf(selected);
    if (i >= 0 && list?.row(i)) rowsEl.setAttribute("aria-activedescendant", `cmp-row-${i}`);
    else rowsEl.removeAttribute("aria-activedescendant");
  }

  /** `follow`: the user picked it, so it is selected in the open model, and its view is shown side by side. */
  function selectKey(key: string | null, follow: boolean) {
    // Picked on a view while its folder is closed or the filter hides it: show it again.
    if (key !== null && indexOf(key) < 0 && result?.changes.some((c) => keyOf(c) === key)) {
      closed = new Set();
      drawTree();
      if (indexOf(key) < 0) {
        filter = noFilter();
        drawTree();
      }
    }
    selected = key;
    const i = indexOf(key);
    const row = tree.rows[i];
    if (row) {
      list?.row(i, true)?.scrollIntoView({ block: "nearest" });
      fill();
    }
    markSelected();
    const there = follow && row?.change ? host.open(row.change) : null;
    drawDetail(there);
    if (host.viewsShown()) {
      const at = row && viewOf(row);
      if (at) views.show(at.view, at.focus);
    }
  }

  /** The view a row is about, and what to look at there. */
  function viewOf(row: Row): { view: string; focus: string | null } | null {
    if (row.type === "view") return { view: row.view.id, focus: null };
    const view = row.change ? stateOf(row.change).view : null;
    return view ? { view, focus: row.change!.id } : null;
  }

  function sideBySide(row: Row) {
    const at = viewOf(row);
    if (!at) return;
    host.showViews();
    views.show(at.view, at.focus);
  }

  rowsEl.addEventListener("click", (ev) => {
    const target = ev.target as HTMLElement;
    const key = target.closest<HTMLElement>(".cmp-row")?.dataset.key;
    if (!key) return;
    rowsEl.focus();
    if (target.dataset.toggle) return setOpen(key, closed.has(key));
    selectKey(key, true);
  });
  rowsEl.addEventListener("dblclick", (ev) => {
    const row = tree.rows[indexOf((ev.target as HTMLElement).closest<HTMLElement>(".cmp-row")?.dataset.key ?? null)];
    if (row?.type === "folder") setOpen(row.key, !row.open);
    else if (row) sideBySide(row);
  });
  rowsEl.addEventListener("keydown", (ev) => {
    if (ev.ctrlKey || ev.metaKey || ev.altKey) return;
    const i = indexOf(selected);
    const row = tree.rows[i];
    const page = Math.max(1, Math.floor(rowsEl.clientHeight / 23) - 1);
    const to = { ArrowDown: i + 1, ArrowUp: Math.max(0, i - 1), Home: 0, End: tree.rows.length - 1, PageDown: i + page, PageUp: Math.max(0, i - page) }[ev.key];
    if (to !== undefined) {
      const next = tree.rows[Math.min(to, tree.rows.length - 1)];
      if (next) selectKey(next.key, true);
    } else if (ev.key === "ArrowRight" && row && row.type !== "object") {
      if (!row.open) setOpen(row.key, true);
      else if (tree.rows[i + 1]?.level > row.level) selectKey(tree.rows[i + 1].key, true);
    } else if (ev.key === "ArrowLeft" && row) {
      if (row.type !== "object" && row.open) setOpen(row.key, false);
      else {
        let up = i - 1;
        while (up >= 0 && tree.rows[up].level >= row.level) up--;
        if (up >= 0) selectKey(tree.rows[up].key, true);
      }
    } else if (ev.key === "Enter" && row) sideBySide(row);
    else return;
    ev.preventDefault();
  });

  // ── the fields of the selected object ──

  /** A value in the reader's words. All values become text nodes, never HTML. */
  function valueText(f: FieldDifference, side: "before" | "after"): string {
    const v = f[side];
    if (f.field === "stored") return "";
    if (v === null) return "";
    switch (f.field) {
      case "type":
        return typeName(v);
      case "viewpoint":
        return host.viewpointName(v);
      case "size":
        return v.replaceAll("-1", t("default"));
      case "image":
        return t("{n} bytes", { n: count(Number(v)) });
      case "attribute":
        return f.key === "accessType" ? (ACCESS[v] ?? v) : v;
      default:
        return v;
    }
  }

  function valueCell(f: FieldDifference, side: "before" | "after"): HTMLElement {
    const v = f[side];
    if (v === null) return h("div", { className: "none" }, t("(none)"));
    if (v === "") return h("div", { className: "none" }, t("(empty)"));
    const text = valueText(f, side);
    const cell = h("div", { className: `cmp-value ${side}` }, text.length > TEXT_PART ? `${text.slice(0, TEXT_PART)}…` : text);
    // Two things of one name: the ids tell them apart.
    const id = side === "before" ? f.beforeId : f.afterId;
    if (id && f.before === f.after) cell.append(h("span", { className: "muted" }, ` (${id})`));
    return cell;
  }

  /** Long texts are shown once, with the lines that came and went marked. */
  const isLong = (f: FieldDifference) =>
    ["documentation", "purpose", "text", "property", "other"].includes(f.field) &&
    !!f.before &&
    !!f.after &&
    (f.before.includes("\n") || f.after.includes("\n") || f.before.length + f.after.length > 200);

  function lines(f: FieldDifference): HTMLElement {
    const box = h("div", { className: "cmp-lines" });
    const cut = (s: string) => (s.length > TEXT_PART ? `${s.slice(0, TEXT_PART)}…` : s);
    for (const l of diffLines(cut(f.before!), cut(f.after!))) {
      const mark = l.mark === "added" ? SIGNS.added : l.mark === "removed" ? SIGNS.removed : " ";
      const line = h(l.mark === "added" ? "ins" : l.mark === "removed" ? "del" : "div", {}, h("span", { className: "cmp-mark" }, mark), l.text || " ");
      box.append(line);
    }
    return box;
  }

  function fieldsTable(c: ObjectChange): HTMLElement {
    const both = c.change === "changed" || c.change === "moved";
    const sidesShown = both ? (["before", "after"] as const) : c.change === "added" ? (["after"] as const) : (["before"] as const);
    const table = h("table", { className: "cmp-fields" });
    const head = table.createTHead().insertRow();
    head.append(h("th", { scope: "col" }, t("Field")), ...sidesShown.map((s) => h("th", { scope: "col" }, s === "before" ? t("Before") : t("Now"))));
    const rows = table.createTBody();
    for (const f of c.fields) {
      const tr = rows.insertRow();
      tr.dataset.field = f.field;
      if (f.key) tr.dataset.key = f.key;
      const name = h("th", { scope: "row" }, fieldName(f));
      if (f.aspect !== "meaning") name.append(h("span", { className: "cmp-aspect" }, f.aspect === "layout" ? t("layout") : t("order")));
      tr.append(name);
      if (f.field === "stored")
        tr.append(h("td", { colSpan: sidesShown.length }, t("The content is the same; only the way it is written in the file differs.")));
      else if (f.field === "order" && f.before === f.after)
        tr.append(h("td", { colSpan: sidesShown.length }, t("Objects of the same name follow each other in another order.")));
      else if (f.field === "image" && f.before === f.after) tr.append(h("td", { colSpan: sidesShown.length }, t("Another picture of the same size in bytes.")));
      else if (both && isLong(f)) tr.append(h("td", { colSpan: 2 }, lines(f)));
      else tr.append(...sidesShown.map((s) => h("td", {}, valueCell(f, s))));
    }
    return table;
  }

  /** `there`: whether the open model has the object; `null`: not asked. */
  function drawDetail(there: boolean | null = null) {
    detail.replaceChildren();
    const row = tree.rows[indexOf(selected)];
    if (!result || !row) return;
    const c = row.change;
    const title = h("div", { className: "cmp-title" }, sign(c?.change ?? null));
    if (c) {
      const s = stateOf(c);
      const kind = s.kind && c.object !== "folder" && c.object !== "relationship" && c.object !== "connection" ? typeName(s.kind) : OBJECT[c.object];
      title.append(h("strong", {}, nameOf(c)), h("span", { className: "muted" }, `${CHANGE[c.change]} · ${kind}`));
    } else title.append(h("strong", {}, (row.type === "folder" ? row.folder.name : row.type === "view" ? row.view.name : "") || t("(unnamed)")));
    detail.append(title);
    if (c) {
      const { folder, view } = placesOf(result)(stateOf(c));
      const place = [folder, view && t("on {view}", { view })].filter(Boolean).join(" · ");
      if (place) detail.append(h("div", { className: "muted cmp-place" }, place));
    }
    const actions = h("div", { className: "q-actions" });
    if (viewOf(row)) {
      actions.append(button(t("Views Side by Side"), "side-by-side", () => sideBySide(row), t("The view before and now, with the differences marked")));
      const view = viewOf(row)!.view;
      const v = result.views.find((x) => x.id === view);
      // The open model is one of the two sides.
      if (v && (otherFirst ? v.inAfter : v.inBefore))
        actions.append(button(t("Open View"), "open-view", () => void host.openView(view), t("In the open model, to edit it")));
    }
    if (actions.childElementCount) detail.append(actions);
    if (there === false) detail.append(h("p", { className: "muted cmp-gone" }, t("Not in the open model.")));
    if (c?.fields.length) detail.append(fieldsTable(c));
    else if (c) detail.append(h("p", { className: "muted" }, t("No further data.")));
    if (row.type === "view" && !(row.view.inBefore && row.view.inAfter))
      detail.append(h("p", { className: "muted" }, t("With {contents}.", { contents: contents(row.view) })));
    else if (row.type !== "object" && row.count)
      detail.append(h("p", { className: "muted" }, row.count === 1 ? t("1 change is in it.") : t("{n} changes are in it.", { n: count(row.count) })));
  }

  // ── export ──

  function exportCsv() {
    if (!result) return;
    const texts: CompareTexts = { object: (k) => OBJECT[k], change: (k) => CHANGE[k], type: typeName, field: fieldName, value: valueText };
    const headers = [t("Change"), t("Object"), t("Type"), t("Name"), t("Id"), t("Folder"), t("View"), t("Field"), t("Before"), t("Now")];
    host.download("comparison.csv", host.csv(headers, tableRows(result, tree.shown, texts)), "text/csv;charset=utf-8");
  }

  draw();

  return {
    compareWithFile,
    compareWithVersion: (version) => start({ version }),
    modelChanged() {
      if (!result) return;
      if (!outdated) {
        outdated = true;
        drawNotes();
        views.refresh();
      }
    },
    reset() {
      opened++;
      close();
    },
    shown() {
      drawHead();
      fill();
    },
    views,
  };
}
