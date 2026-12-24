// Query tab (story 23.2): ask the model with patterns (docs/query-language.md), see the place of a
// mistake, get the result as a table, and go from it to the model: select, open, show on the view
// and in the Visualiser, copy, export. Queries are kept under a name in this browser, never in the
// model file. The language runs in the core (crates/archimate-core/src/graph_query); what needs no
// page is in query-text.ts.
//
// A query runs on the main thread and stops it for up to one or two seconds at the core's step
// limit, so "Running…" is painted before the call. A result is never fetched again by itself: after
// a change to the model it is marked as possibly out of date.

import { conceptLabel } from "./analysis";
import { dialog, field, para } from "./exchange";
import type { GraphCell } from "./generated/GraphCell";
import type { GraphQueryError } from "./generated/GraphQueryError";
import type { GraphQueryErrorCode } from "./generated/GraphQueryErrorCode";
import type { GraphQueryResult } from "./generated/GraphQueryResult";
import { lang, t } from "./i18n";
import { fitIcons, label } from "./palette";
import { cellText, conceptIds, errorPlace, EXAMPLES, REFERENCE_URL, sortRows, withSuggestion, type Names } from "./query-text";
import { fillViewport, RowChunks } from "./row-chunks";

export interface QueryModel {
  graphQuery(query: string, options: unknown): string;
}

export interface QueryPanelHost {
  model(): QueryModel | null;
  /** Inspect a concept and select it on the open view and in the tree; false: it is gone. */
  open(id: string): boolean;
  /** Open a view; false: it is gone. */
  openView(id: string): boolean;
  /** Select these concepts on the open view: how many are on it; `null`: no view is open. */
  selectOnView(ids: string[]): number | null;
  showInVisualiser(ids: string[]): void;
  /** An object's name now, `null` if it is gone. */
  name(id: string): string | null;
  /** The rows as a CSV file, with the settings of the CSV export; `copy`: tab-separated text for the clipboard. */
  csv(headers: string[], rows: (string | number)[][], copy: boolean): Uint8Array;
  /** Offer `content` as a download named after the model. */
  download(suffix: string, content: Uint8Array, type: string): void;
}

// ── kept in this browser ──

const TEXT_KEY = "beam.query";
const SAVED_KEY = "beam.queries";

interface SavedQuery {
  name: string;
  query: string;
}

function keep(key: string, value: string): boolean {
  try {
    localStorage.setItem(key, value);
    return true;
  } catch {
    // private window or blocked storage: kept for this page only
    return false;
  }
}

function kept(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

/** The saved queries when the browser does not store them. */
let memory: SavedQuery[] | null = null;

/** Read each time: another tab may have saved one. */
function loadSaved(): SavedQuery[] {
  if (memory) return memory;
  try {
    const list = JSON.parse(kept(SAVED_KEY) ?? "[]") as Partial<SavedQuery>[];
    return Array.isArray(list) ? list.filter((q): q is SavedQuery => typeof q?.name === "string" && typeof q.query === "string") : [];
  } catch {
    return [];
  }
}

function storeSaved(list: SavedQuery[]) {
  list.sort((a, b) => a.name.localeCompare(b.name, lang));
  memory = keep(SAVED_KEY, JSON.stringify(list)) ? null : list;
}

// ── drawing ──

/** Up to this many rows are drawn at once. */
const WHOLE_TABLE = 200;
/** Entries of a list or path drawn before "… more". */
const LIST_PART = 20;
/** Characters of a text drawn in a cell. */
const TEXT_PART = 1000;

const ERRORS: Record<GraphQueryErrorCode, string> = {
  syntax: t("Not a complete query"),
  unsupported: t("Not supported by Beam"),
  "read-only": t("Queries only read the model"),
  "unknown-name": t("Unknown name"),
  type: t("Values that do not fit"),
  limit: t("Too much for one query"),
};

const HELP: [string, string][] = [
  [t("All application components with their documentation"), EXAMPLES.type],
  [t("Application components that serve and realize nothing"), EXAMPLES.unserved],
  [t("Elements that are on no view"), EXAMPLES.hidden],
  [t("The views of each business element"), EXAMPLES.views],
  [t("The elements with the most relationships"), EXAMPLES.connected],
  [t("Elements per value of the property “Owner”"), EXAMPLES.property],
  [t("The shortest way from each actor to the applications"), EXAMPLES.path],
];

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

export interface QueryPanel {
  /** Put a query into the field (Ctrl+Z in the field takes it back) and go there. The tab has to be shown. */
  setQuery(text: string): void;
  /** The model changed: the result may be out of date. */
  modelChanged(): void;
  /** Another model was opened: its results are not this one's. */
  reset(): void;
}

export function initQueryPanel(root: HTMLElement, host: QueryPanelHost): QueryPanel {
  const names: Names = { label, name: (id) => host.name(id) };

  /** The last result, its rows in model order, and the query it answers. */
  let result: (GraphQueryResult & { query: string; ms: number }) | null = null;
  /** The rows as shown: sorted by a column, or `result.rows`. */
  let rows: GraphCell[][] = [];
  let sorted: { column: number; descending: boolean } | null = null;
  let outdated = false;
  let running = false;
  /** Counts the models opened, so that a query started for one is not shown for the next. */
  let opened = 0;
  /** The saved query last loaded or saved: what "Save…" offers as the name. */
  let current = "";
  let list: RowChunks | null = null;

  // ── the query ──

  const input = h("textarea", { className: "q-text", spellcheck: false, value: kept(TEXT_KEY) ?? "" });
  input.placeholder = "MATCH (a:ApplicationComponent)-[:Serving]->(p:BusinessProcess)\nRETURN a, p";
  input.setAttribute("aria-label", t("Query"));
  input.setAttribute("aria-describedby", "query-error");
  // The browser would offer its own completions over the text.
  input.setAttribute("autocomplete", "off");
  input.setAttribute("autocapitalize", "off");
  const runBtn = button(`▶ ${t("Run")}`, "run", () => void run(), t("Run (Ctrl+Enter)"));
  runBtn.className = "primary";
  const savedList = h("select", { title: t("Queries kept in this browser") });
  savedList.dataset.field = "saved";
  savedList.setAttribute("aria-label", t("Saved queries"));
  const saveBtn = button(t("Save…"), "save", () => void save(), t("Keep this query under a name, in this browser"));
  const renameBtn = button(t("Rename…"), "rename", () => void rename());
  const deleteBtn = button(t("Delete"), "delete", () => void remove());
  const helpBtn = button(t("Help"), "help", () => showHelp(help.hidden), t("Example queries and the parts of a pattern"));
  const error = h("div", { className: "q-error", id: "query-error", hidden: true });
  error.setAttribute("role", "alert");
  const side = h("div", { className: "q-side" }, h("div", { className: "q-bar" }, runBtn, helpBtn, savedList, saveBtn, renameBtn, deleteBtn), input);

  // ── the result ──

  const status = h("span", { className: "q-status" });
  status.setAttribute("role", "status");
  const actions = h(
    "span",
    { className: "q-actions" },
    button(t("Select on View"), "select-on-view", selectOnView, t("Select the concepts of the result on the open view")),
    button(t("Show in Visualiser"), "visualise", showInVisualiser, t("A graph of the elements of the result and the relationships between them")),
    button(t("Copy"), "copy", () => void copy(), t("Copy the table, to paste it into a spreadsheet")),
    button(t("Export CSV…"), "export", exportCsv, t("The table as a CSV file, with the delimiter and encoding of the CSV export")),
  );
  const notes = h("div", { className: "q-notes" });
  const table = h("div", { className: "q-table", tabIndex: 0 });
  table.setAttribute("aria-label", t("Result"));
  const help = h("div", { className: "q-help" });
  const main = h("div", { className: "q-main" }, h("div", { className: "q-head" }, status, actions), error, notes, table, help);
  root.replaceChildren(side, main);

  table.addEventListener("scroll", fill);
  new ResizeObserver(fill).observe(table);
  function fill() {
    const l = list;
    if (l) fillViewport(table, () => [l], false);
  }

  // Keys here are not the app's: Space presses a button, and Ctrl+C copies what is marked in the table.
  root.addEventListener("keydown", (ev) => {
    const mod = ev.ctrlKey || ev.metaKey;
    if (mod && ev.key === "Enter") {
      ev.preventDefault();
      void run();
    }
    if (ev.key === " " || (mod && ev.key.toLowerCase() === "c" && !getSelection()?.isCollapsed)) ev.stopPropagation();
  });

  input.addEventListener("input", () => {
    keep(TEXT_KEY, input.value);
    // Its place is in the old text.
    showError(null);
    drawSaved();
  });

  /** Replace a part of the text as if typed, so the field's own undo takes it back. */
  function replaceText(from: number, to: number, text: string) {
    input.focus();
    input.setSelectionRange(from, to);
    // The only way to write into a text field that keeps its undo; the event "input" comes with it.
    if (document.execCommand(text ? "insertText" : "delete", false, text)) return;
    input.setRangeText(text, from, to, "end");
    input.dispatchEvent(new Event("input"));
  }

  function setQuery(text: string) {
    if (text !== input.value) replaceText(0, input.value.length, text);
    input.focus();
    input.setSelectionRange(0, 0);
    input.scrollTop = 0;
  }

  // ── running ──

  async function run(query = input.value) {
    if (running) return;
    if (!host.model()) {
      status.textContent = t("Open a model first");
      return;
    }
    if (!query.trim()) {
      showHelp(true);
      input.focus();
      return;
    }
    running = true;
    const model = opened;
    showError(null);
    runBtn.disabled = true;
    root.setAttribute("aria-busy", "true");
    status.textContent = t("Running…");
    status.classList.add("busy");
    await painted();
    try {
      if (model !== opened) return;
      const start = performance.now();
      const answer = JSON.parse(host.model()!.graphQuery(query, undefined)) as GraphQueryResult;
      result = { ...answer, query, ms: performance.now() - start };
      rows = result.rows;
      sorted = null;
      outdated = false;
      showHelp(false);
      drawResult();
    } catch (e) {
      result = null;
      showHelp(false);
      drawResult();
      showError(e, query);
    } finally {
      running = false;
      runBtn.disabled = false;
      root.removeAttribute("aria-busy");
      status.classList.remove("busy");
      if (model !== opened) drawResult();
    }
  }

  /** `query`: the text the error is in. */
  function showError(e: unknown, query = "") {
    input.setAttribute("aria-invalid", String(e !== null));
    error.hidden = e === null;
    error.replaceChildren();
    if (e === null) return;
    const message = e instanceof Error ? e.message : t("Error");
    let known: GraphQueryError;
    try {
      known = JSON.parse(message) as GraphQueryError;
    } catch {
      // Not from the language: the core has stopped after an internal error.
      error.append(h("div", {}, message));
      return;
    }
    const place = errorPlace(query, known.offset, known.length);
    const where = button(t("Line {line}, column {column}", { line: place.line, column: place.column }), "show-error", () => {
      input.focus();
      input.setSelectionRange(known.offset, known.offset + known.length);
    });
    where.className = "link";
    where.title = t("Select this place in the query");
    where.disabled = query !== input.value;
    const mark = h("mark", { textContent: place.marked });
    mark.classList.toggle("empty", !place.marked);
    error.append(
      h("div", {}, h("strong", {}, ERRORS[known.code] ?? t("Error")), " · ", where),
      // The core's message is English; it names what is wrong exactly.
      h("div", { lang: "en" }, known.message),
      h("pre", {}, place.before, mark, place.after),
    );
    const better = withSuggestion(query, known);
    if (better && query === input.value) {
      const fix = button(t("Change to “{name}” and run", { name: known.suggestion! }), "fix", () => {
        const at = known.offset;
        replaceText(at, at + known.length, better.slice(at, better.length - (query.length - at - known.length)));
        void run();
      });
      error.append(fix);
    }
  }

  // ── help ──

  help.append(
    h(
      "p",
      {},
      t(
        "Draw with characters what you look for: elements in round brackets, relationships as arrows between them. Beam finds every place in the model that looks like it.",
      ),
    ),
    h(
      "table",
      {},
      ...(
        [
          ["(a:ApplicationComponent)", t("an element of this type, called a in the rest of the query")],
          ["(e:BusinessLayer)", t("an element of the layer; (e:Element) is any element")],
          ["-[r:Serving|Flow]->", t("one of these relationships, from left to right; --> is any relationship")],
          ["-[*1..3]-", t("1 to 3 relationships in any direction")],
          ["(e)-[:IN_VIEW]->(v:View)", t("the views that show it")],
          ['e.name, e.type, e.prop["Owner"]', t("the name, the type and a property")],
        ] as [string, string][]
      ).map(([code, text]) => h("tr", {}, h("td", {}, h("code", {}, code)), h("td", {}, text))),
    ),
    h("strong", {}, t("Examples (a click puts one into the query field)")),
    h(
      "ul",
      {},
      ...HELP.map(([title, query]) => {
        const insert = button(title, "example", () => setQuery(query), query);
        insert.className = "link";
        return h("li", {}, insert);
      }),
    ),
    h("p", {}, h("a", { href: REFERENCE_URL, target: "_blank", rel: "noopener noreferrer" }, t("The whole language, with a result for every example"))),
  );

  function showHelp(on: boolean) {
    help.hidden = !on;
    table.hidden = on || !result?.rows.length;
    helpBtn.setAttribute("aria-expanded", String(on));
    if (!on) fill();
  }

  // ── the table ──

  function drawResult() {
    actions.hidden = !result?.rows.length;
    drawNotes();
    table.replaceChildren();
    list = null;
    if (!result) {
      rows = [];
      status.textContent = "";
      table.hidden = true;
      return;
    }
    const ms = result.ms < 1000 ? `${Math.max(1, Math.round(result.ms))} ms` : `${(result.ms / 1000).toFixed(1)} s`;
    status.textContent =
      rows.length === 1
        ? t("1 row, {time}", { time: ms })
        : rows.length
          ? t("{n} rows, {time}", { n: count(rows.length), time: ms })
          : t("Nothing found, {time}", { time: ms });
    const ids = conceptIds(rows);
    for (const name of ["select-on-view", "visualise"]) actions.querySelector<HTMLButtonElement>(`[data-action="${name}"]`)!.hidden = !ids.length;
    drawTable();
  }

  function drawNotes() {
    notes.replaceChildren();
    if (!result) return;
    if (result.truncated) {
      const text = t("Only the first {n} rows are shown, there are more. Add conditions, or count them.", { n: count(result.rows.length) });
      notes.append(h("div", { className: "q-note truncated" }, text));
    }
    if (outdated) {
      const query = result.query;
      const again = button(t("Run again"), "again", () => void run(query));
      notes.append(h("div", { className: "q-note outdated" }, t("The model has changed since; this result may be out of date.") + " ", again));
    }
  }

  /**
   * Rows and cells are boxes with the roles of a table: `RowChunks` puts groups of rows into boxes of
   * their own, which an HTML table does not allow. So every row lays out its columns itself, by the
   * same widths, which come from the texts of the first rows.
   */
  function drawTable() {
    table.hidden = !rows.length || !help.hidden;
    table.replaceChildren();
    list = null;
    if (!result || !rows.length) return;
    const { columns } = result;
    const sample = rows.slice(0, 200);
    const numbers = columns.map((_, c) => sample.every((r) => r[c].kind === "number" || r[c].kind === "null") && sample.some((r) => r[c].kind === "number"));
    const widths = columns.map((name, c) => Math.min(45, Math.max(6, name.length + 3, ...sample.map((r) => room(r[c])))));
    const least = widths.map((w) => Math.min(w, 18));

    const grid = h("div", { className: "q-grid" });
    grid.style.minWidth = `calc(${least.reduce((a, b) => a + b, 0)}ch + ${columns.length * 13}px)`;
    grid.style.setProperty("--columns", widths.map((w, c) => `minmax(calc(${least[c]}ch + 13px), ${w}fr)`).join(" "));
    table.setAttribute("role", "table");
    table.setAttribute("aria-rowcount", String(rows.length + 1));
    const head = h("div", { className: "q-row q-columns" });
    head.setAttribute("role", "row");
    head.setAttribute("aria-rowindex", "1");
    columns.forEach((name, c) => {
      const on = sorted?.column === c ? sorted : null;
      const sort = button(name + (on ? (on.descending ? " ▾" : " ▴") : ""), "sort", () => sortBy(c), `${name}\n${t("Sort")}`);
      const cell = h("div", { className: numbers[c] ? "num" : "" }, sort);
      cell.setAttribute("role", "columnheader");
      cell.setAttribute("aria-sort", on ? (on.descending ? "descending" : "ascending") : "none");
      head.append(cell);
    });
    const headGroup = h("div", { className: "q-columns-group" }, head);
    const body = h("div");
    for (const group of [headGroup, body]) group.setAttribute("role", "rowgroup");
    grid.append(headGroup, body);
    table.append(grid);
    table.scrollTop = 0;
    list = new RowChunks(
      body,
      {
        make: (from, to) => rows.slice(from, to).map((row, i) => rowOf(row, from + i, numbers)),
        // A guess; a drawn row has its own height.
        height: () => 25,
        drawn: (drawn) => fitIcons(...drawn),
      },
      rows.length,
      rows.length <= WHOLE_TABLE,
    );
    fill();
  }

  /** The width a cell would like, in characters. */
  function room(cell: GraphCell): number {
    if (cell.kind === "path" || cell.kind === "in-view" || (cell.kind === "list" && cell.items.length > 2)) return 45;
    // An icon, or the type of a relationship.
    const more = cell.kind !== "concept" ? 2 : cell.type.endsWith("Relationship") ? label(cell.type).length + 4 : 6;
    return cellText(cell, names).length + more;
  }

  function rowOf(row: GraphCell[], i: number, numbers: boolean[]): HTMLElement {
    const el = h("div", { className: "q-row" });
    el.setAttribute("role", "row");
    el.setAttribute("aria-rowindex", String(i + 2));
    row.forEach((value, c) => {
      const cell = h("div", { className: numbers[c] ? "num" : "" }, ...draw(value));
      cell.setAttribute("role", "cell");
      el.append(cell);
    });
    return el;
  }

  /** A value for a cell. All names and texts become text nodes, never HTML. */
  function draw(cell: GraphCell): (Node | string)[] {
    switch (cell.kind) {
      case "null":
        return [h("span", { className: "q-null" }, "null")];
      case "bool":
      case "number":
        return [String(cell.value)];
      case "text": {
        const text = cell.value.length > TEXT_PART ? cell.value.slice(0, TEXT_PART) + "…" : cell.value;
        return [h("span", { className: "q-long", title: text.length > 40 ? text : "" }, text)];
      }
      case "concept": {
        const concept = conceptLabel({ name: cell.name, kind: cell.type });
        if (cell.name.length > 40)
          concept.title = `${cell.name}
${concept.title}`;
        return [link(concept, cell.id, cell.name, false)];
      }
      case "view":
        return [viewLink(cell.id, cell.name)];
      case "in-view": {
        const concept = names.name(cell.concept) ?? cell.concept;
        return [link(concept || t("(unnamed)"), cell.concept, concept, false), ` ${t("on")} `, viewLink(cell.view, names.name(cell.view) ?? cell.view)];
      }
      case "list":
        if (!cell.items.length) return [h("span", { className: "q-null" }, t("(empty list)"))];
        return parts(
          cell.items.map((item) => () => (item.kind === "list" ? ["[", ...draw(item), "]"] : draw(item))),
          ", ",
        );
      case "path":
        return parts(
          cell.nodes.map((node, i) => () => {
            const by = i ? cell.relationships[i - 1] : null;
            if (!by) return draw(node);
            const step = by.kind === "in-view" ? h("span", { className: "muted" }, t("on")) : h("span", { className: "q-step" }, ...draw(by));
            return [step, " ", ...draw(node)];
          }),
          " ",
        );
    }
  }

  /** The first entries of a long list, and a button that adds the others. */
  function parts(items: (() => (Node | string)[])[], between: string): (Node | string)[] {
    const join = (some: typeof items) => some.flatMap((make, i) => (i ? [between, ...make()] : make()));
    if (items.length <= LIST_PART) return join(items);
    const more = button(t("… {n} more", { n: count(items.length - LIST_PART) }), "more", () => {
      const rest = join(items.slice(LIST_PART));
      more.replaceWith(...rest);
      fitIcons(...rest.filter((n): n is HTMLElement => n instanceof HTMLElement));
      rest.find((n): n is HTMLElement => n instanceof HTMLButtonElement)?.focus();
    });
    more.className = "link";
    return [...join(items.slice(0, LIST_PART)), between, more];
  }

  /** The object of a cell, to click. */
  function link(content: HTMLElement | string, id: string, name: string, view: boolean): HTMLElement {
    const b = h("button", { type: "button", className: "an-node q-object" }, content);
    b.dataset.id = id;
    b.addEventListener("click", () => {
      if (!(view ? host.openView(id) : host.open(id))) status.textContent = t("“{name}” is no longer in the model", { name: name || id });
    });
    return b;
  }

  function viewLink(id: string, name: string): HTMLElement {
    const text = h("span", { className: "q-view", title: t("Open this view") }, name || t("(unnamed view)"));
    return link(text, id, name, true);
  }

  /** Up, down, then the order of the query again. Only the table changes. */
  function sortBy(column: number) {
    if (!result) return;
    if (sorted?.column !== column) sorted = { column, descending: false };
    else sorted = sorted.descending ? null : { column, descending: true };
    rows = sorted ? sortRows(result.rows, sorted.column, sorted.descending, lang, names) : result.rows;
    drawTable();
    table.querySelectorAll<HTMLElement>('[data-action="sort"]')[column]?.focus();
  }

  // ── from the result to the model, and out ──

  function selectOnView() {
    const ids = conceptIds(rows);
    const found = host.selectOnView(ids);
    status.textContent = found === null ? t("Open a view first") : t("{n} of {total} concepts are on this view", { n: count(found), total: count(ids.length) });
  }

  function showInVisualiser() {
    host.showInVisualiser(conceptIds(rows));
  }

  const plain = () => rows.map((row) => row.map((c) => (c.kind === "number" ? c.value : cellText(c, names))));

  function exportCsv() {
    if (!result) return;
    host.download("query.csv", host.csv(result.columns, plain(), false), "text/csv;charset=utf-8");
  }

  async function copy() {
    if (!result) return;
    try {
      await navigator.clipboard.writeText(new TextDecoder().decode(host.csv(result.columns, plain(), true)));
      status.textContent = rows.length === 1 ? t("1 row copied") : t("{n} rows copied", { n: count(rows.length) });
    } catch {
      status.textContent = t("The browser did not allow copying");
    }
  }

  // ── saved queries ──

  /** The list shows the saved query that is in the field, if it is one. */
  function drawSaved() {
    const saved = loadSaved();
    const at = saved.findIndex((q) => q.name === current && q.query === input.value);
    savedList.replaceChildren(
      new Option(saved.length ? t("(saved queries)") : t("(no saved queries)"), ""),
      ...saved.map((q, i) => new Option(q.name, String(i))),
    );
    savedList.value = at < 0 ? "" : String(at);
    savedList.disabled = !saved.length;
    renameBtn.hidden = deleteBtn.hidden = at < 0;
    saveBtn.disabled = !input.value.trim();
  }

  // Another tab may have saved one since.
  savedList.addEventListener("pointerdown", drawSaved);
  savedList.addEventListener("change", () => {
    const chosen = loadSaved()[Number(savedList.value)] as SavedQuery | undefined;
    if (!savedList.value || !chosen) return drawSaved();
    current = chosen.name;
    setQuery(chosen.query);
    drawSaved();
    savedList.focus();
  });

  async function askName(title: string, value: string): Promise<string | null> {
    const name = h("input", { name: "query-name", value });
    const asked = dialog(
      title,
      [field(t("Name"), name)],
      [
        { label: t("Cancel"), value: "" },
        { label: t("Save"), value: "ok", primary: true },
      ],
      "query-name-dialog",
    );
    name.select();
    name.focus();
    // Enter would press the first button, "Cancel".
    name.addEventListener("keydown", (ev) => {
      if (ev.key !== "Enter") return;
      ev.preventDefault();
      name.form!.querySelector<HTMLButtonElement>(".primary")!.click();
    });
    return (await asked) === "ok" ? name.value.trim() || null : null;
  }

  async function confirmed(title: string, text: string, yes: string): Promise<boolean> {
    const buttons = [
      { label: t("Cancel"), value: "" },
      { label: yes, value: "ok", primary: true },
    ];
    return (await dialog(title, [para(text)], buttons, "query-confirm-dialog")) === "ok";
  }

  /** May `name` be used: free, `own` already, or the user lets it go. */
  async function mayTake(name: string, own: string): Promise<boolean> {
    if (name === own || !loadSaved().some((q) => q.name === name)) return true;
    return confirmed(t("Saved queries"), t("There is already a query “{name}”. Replace it?", { name }), t("Replace"));
  }

  async function save() {
    const query = input.value;
    const name = await askName(t("Save Query"), current);
    if (!name || !(await mayTake(name, current))) return;
    storeSaved([...loadSaved().filter((q) => q.name !== name), { name, query }]);
    current = name;
    drawSaved();
  }

  async function rename() {
    const old = current;
    const name = await askName(t("Rename Query"), old);
    if (!name || name === old || !(await mayTake(name, old))) return;
    storeSaved(
      loadSaved()
        .filter((q) => q.name !== name)
        .map((q) => (q.name === old ? { ...q, name } : q)),
    );
    current = name;
    drawSaved();
  }

  async function remove() {
    const name = current;
    if (!(await confirmed(t("Saved queries"), t("Delete the saved query “{name}”?", { name }), t("Delete")))) return;
    storeSaved(loadSaved().filter((q) => q.name !== name));
    current = "";
    drawSaved();
  }

  // The name of the saved query that was in the field before a reload.
  current = loadSaved().find((q) => q.query === input.value)?.name ?? "";
  drawSaved();
  drawResult();
  showHelp(true);

  return {
    setQuery,
    modelChanged() {
      if (!result || outdated) return;
      outdated = true;
      drawNotes();
    },
    reset() {
      opened++;
      result = null;
      outdated = false;
      showError(null);
      drawResult();
      showHelp(true);
    },
  };
}
