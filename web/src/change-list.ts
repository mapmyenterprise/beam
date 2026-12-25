// A list of changes with its filter and the fields of the selected one, before and after: the part that
// the Compare tab (story 59) and the import review (story 61) share. The changes are a tree by folder
// and view, of which only the rows in sight are drawn. What the rows are is worked out in
// compare-rows.ts, the words are in change-texts.ts. The review adds checkboxes to rows and fields.

import {
  buildRows,
  CHANGES,
  diffLines,
  keyOf,
  noFilter,
  placesOf,
  SIGNS,
  stateOf,
  type CompareTexts,
  type CompareFilter,
  type ObjectGroup,
  type Row,
  type Rows,
} from "./compare-rows";
import { ACCESS, button, CHANGE, count, describe, fieldName, GROUPS, h, isConcept, nameOf, OBJECT, sign, typeName, what } from "./change-texts";
import type { ComparedField } from "./generated/ComparedField";
import type { Comparison } from "./generated/Comparison";
import type { FieldDifference } from "./generated/FieldDifference";
import type { ObjectChange } from "./generated/ObjectChange";
import type { ObjectChangeKind } from "./generated/ObjectChangeKind";
import { t } from "./i18n";
import type { Taken } from "./import-decisions";
import { elementIcon, fitIcons } from "./palette";
import { fillViewport, RowChunks } from "./row-chunks";

/** Up to this many rows are drawn at once. */
const WHOLE_LIST = 200;
/** Characters of a value drawn. */
const TEXT_PART = 20_000;
const ROW_HEIGHT = 23;

/** Checkboxes at rows and fields; `null`: there is nothing to decide. */
export interface Choosing {
  row(row: Row): Taken | null;
  toggleRow(row: Row): void;
  field(c: ObjectChange, f: FieldDifference): Taken | null;
  toggleField(c: ObjectChange, f: FieldDifference): void;
  /** What the checkbox of a row does, for its tooltip. */
  hint(row: Row): string;
}

export interface ChangeListOptions {
  /** Begins the ids of the rows; each list on the page has its own. */
  prefix: string;
  viewpointName(id: string): string;
  /** The heading of the values there were; without it “Before”. */
  before?: string;
  /** The heading of the values that a change brings. */
  after: string;
  /** A row was selected; `follow`: by the user. Called before the fields are drawn. */
  picked?(row: Row | null, follow: boolean): void;
  /** Enter or a double-click on a row (Enter also on a folder). */
  activate?(row: Row): void;
  /** What the selected row has besides its fields: buttons, and lines below them. */
  extras?(row: Row): { actions?: HTMLElement[]; lines?: HTMLElement[] };
  /** A word at the end of a row. */
  badge?(c: ObjectChange): string | null;
  choose?: Choosing;
  /** A word before the filter. */
  lead?: string;
}

const NOTHING: Rows = { rows: [], shown: [], tally: { added: 0, removed: 0, changed: 0, moved: 0 } };

/** What a view that is new or gone as a whole has on it. */
const contents = (v: { added: number; removed: number }) => {
  const n = v.added + v.removed;
  return n === 1 ? t("1 figure or connection") : t("{n} figures and connections", { n: count(n) });
};

/** The view a row is about, and what to look at there. */
export function viewOf(row: Row): { view: string; focus: string | null } | null {
  if (row.type === "view") return { view: row.view.id, focus: null };
  const view = row.change ? stateOf(row.change).view : null;
  return view ? { view, focus: row.change!.id } : null;
}

/** Show `state` in a checkbox. */
export function setBox(box: HTMLInputElement, state: Taken | null) {
  box.checked = state === "on";
  box.indeterminate = state === "some";
}

export class ChangeList {
  readonly bar = h("div", { className: "cmp-filter", role: "group", ariaLabel: t("Filter changes") });
  readonly #rowsEl = h("div", { className: "cmp-list", tabIndex: 0 });
  readonly #detail = h("div", { className: "cmp-detail", tabIndex: 0 });
  readonly body = h("div", { className: "cmp-body" }, this.#rowsEl, this.#detail);
  #result: Comparison | null = null;
  #filter: CompareFilter = noFilter();
  #closed = new Set<string>();
  #tree: Rows = NOTHING;
  #selected: string | null = null;
  #list: RowChunks | null = null;

  constructor(private readonly options: ChangeListOptions) {
    const rowsEl = this.#rowsEl;
    rowsEl.setAttribute("role", "tree");
    rowsEl.setAttribute("aria-label", t("Changes"));
    this.#detail.setAttribute("role", "region");
    this.#detail.setAttribute("aria-label", t("Selected change"));
    rowsEl.addEventListener("scroll", () => this.fill());
    new ResizeObserver(() => this.fill()).observe(rowsEl);
    rowsEl.addEventListener("click", (ev) => this.#click(ev));
    rowsEl.addEventListener("dblclick", (ev) => {
      const target = ev.target as HTMLElement;
      if (target.closest("input")) return;
      const row = this.#row(target.closest<HTMLElement>(".cmp-row")?.dataset.key ?? null);
      if (row?.type === "folder") this.#setOpen(row.key, !row.open);
      else if (row) this.options.activate?.(row);
    });
    rowsEl.addEventListener("keydown", (ev) => this.#key(ev));
  }

  /** The changes the filter shows, in the order of the tree (also those in closed folders). */
  get shown(): ObjectChange[] {
    return this.#tree.shown;
  }

  get selected(): Row | null {
    return this.#row(this.#selected);
  }

  /** Forget the filter, the closed folders and the selection. */
  reset() {
    this.#filter = noFilter();
    this.#closed = new Set();
    this.#selected = null;
  }

  /** List the changes of `result`; the filter and closed folders stay, and what was selected if it is still there. */
  show(result: Comparison | null) {
    this.#result = result;
    this.#drawTree();
    this.select(this.selected?.key ?? this.#firstKey(), false);
  }

  /** Draw what is in sight now; nothing was drawn while the list was hidden. */
  fill() {
    const l = this.#list;
    if (l) fillViewport(this.#rowsEl, () => [l], false);
  }

  /** The decisions changed: the checkboxes follow. */
  updateChoices() {
    for (const el of this.#rowsEl.querySelectorAll<HTMLElement>(".cmp-row")) this.#markChoice(el, this.#tree.rows[Number(el.dataset.row)]);
    this.#drawDetail();
  }

  #row(key: string | null): Row | null {
    return this.#tree.rows[this.#indexOf(key)] ?? null;
  }

  // ── the filter ──

  #drawFilter() {
    const { bar } = this;
    bar.hidden = this.body.hidden = !this.#result?.changes.length;
    // Drawn once; afterwards only its numbers change, so the text field keeps the focus.
    if (!bar.childElementCount) {
      if (this.options.lead) bar.append(h("span", { className: "imp-lead" }, this.options.lead));
      for (const c of CHANGES) {
        const b = button("", "", () => {
          if (!this.#filter.off.delete(c)) this.#filter.off.add(c);
          this.#drawTree();
        });
        b.dataset.change = c;
        bar.append(b);
      }
      const group = h("select", { title: t("Kind of object") });
      group.setAttribute("aria-label", t("Kind of object"));
      group.dataset.field = "group";
      for (const [value, text] of GROUPS) group.add(new Option(text, value));
      group.addEventListener("change", () => {
        this.#filter.group = group.value as ObjectGroup | "";
        this.#drawTree();
      });
      const layout = h("input", { type: "checkbox" });
      layout.dataset.field = "hide-layout";
      layout.addEventListener("change", () => {
        this.#filter.hideLayout = layout.checked;
        this.#drawTree();
      });
      const search = h("input", { type: "search", placeholder: t("Search names…") });
      search.setAttribute("aria-label", t("Search names…"));
      search.dataset.field = "text";
      search.addEventListener("input", () => {
        this.#filter.text = search.value;
        this.#drawTree();
      });
      const layoutLabel = h("label", { title: t("Hide moved and resized figures, bendpoints, colours and orders") }, layout, ` ${t("Hide layout changes")}`);
      bar.append(group, layoutLabel, search);
    }
    const filter = this.#filter;
    for (const b of bar.querySelectorAll<HTMLElement>("[data-change]")) {
      const c = b.dataset.change as ObjectChangeKind;
      b.setAttribute("aria-pressed", String(!filter.off.has(c)));
      b.replaceChildren(
        h("span", { className: `cmp-sign ${c}`, ariaHidden: "true" }, SIGNS[c]),
        ` ${CHANGE[c]} `,
        h("span", { className: "n" }, count(this.#tree.tally[c])),
      );
    }
    bar.querySelector<HTMLSelectElement>('[data-field="group"]')!.value = filter.group;
    bar.querySelector<HTMLInputElement>('[data-field="hide-layout"]')!.checked = filter.hideLayout;
    const search = bar.querySelector<HTMLInputElement>('[data-field="text"]')!;
    if (search.value !== filter.text) search.value = filter.text;
  }

  // ── the rows ──

  #drawTree() {
    const rowsEl = this.#rowsEl;
    const top = rowsEl.scrollTop;
    rowsEl.replaceChildren();
    this.#list = null;
    this.#tree = this.#result ? buildRows(this.#result, this.#filter, this.#closed) : NOTHING;
    const { rows } = this.#tree;
    this.#drawFilter();
    if (!this.#result?.changes.length) return;
    if (!rows.length) rowsEl.append(h("p", { className: "cmp-none" }, t("No change matches the filter.")));
    const holder = h("div");
    holder.setAttribute("role", "presentation");
    rowsEl.append(holder);
    this.#list = new RowChunks(
      holder,
      {
        make: (from, to) => rows.slice(from, to).map((row, i) => this.#rowOf(row, from + i)),
        height: () => ROW_HEIGHT,
        drawn: (drawn) => fitIcons(...drawn),
      },
      rows.length,
      rows.length <= WHOLE_LIST,
    );
    rowsEl.scrollTop = top;
    this.fill();
    this.#markSelected();
  }

  #rowOf(row: Row, i: number): HTMLElement {
    const c = row.change;
    const { choose, prefix } = this.options;
    const el = h("div", { className: "cmp-row", id: `${prefix}-row-${i}` });
    el.append(row.type === "object" ? h("span", { className: "cmp-toggle" }) : this.#toggle(row));
    if (choose) {
      // Not a stop of the Tab key: the list is one, and Space sets the box of the selected row.
      const box = h("input", { type: "checkbox", className: "cmp-box", tabIndex: -1, title: choose.hint(row) });
      box.setAttribute("aria-hidden", "true");
      el.append(box);
    }
    el.append(sign(c?.change ?? null));
    el.setAttribute("role", "treeitem");
    el.setAttribute("aria-level", String(row.level));
    el.setAttribute("aria-selected", String(row.key === this.#selected));
    if (row.type !== "object") el.setAttribute("aria-expanded", String(row.open));
    el.classList.toggle("selected", row.key === this.#selected);
    el.style.paddingLeft = `${(row.level - 1) * 14 + 4}px`;
    el.dataset.key = row.key;
    el.dataset.row = String(i);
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
    const badge = (c && this.options.badge?.(c)) ?? "";
    if (badge) el.append(h("span", { className: "cmp-badge", title: badge }, badge));
    if (more) el.append(h("span", { className: "cmp-what muted", title: more }, more));
    const kind = row.type === "folder" ? OBJECT.folder : row.type === "view" ? OBJECT.view : OBJECT[row.change.object];
    const spoken = c ? describe(c) : (el.querySelector(".cmp-name")!.textContent ?? "");
    el.setAttribute("aria-label", `${kind}, ${spoken}${row.type !== "object" && row.count ? `, ${count(row.count)}` : ""}${badge && `, ${badge}`}`);
    this.#markChoice(el, row);
    return el;
  }

  #markChoice(el: HTMLElement, row: Row | undefined) {
    const choose = this.options.choose;
    if (!choose || !row) return;
    const state = choose.row(row);
    const box = el.querySelector<HTMLInputElement>(".cmp-box")!;
    box.style.visibility = state ? "" : "hidden";
    setBox(box, state);
    if (state) el.setAttribute("aria-checked", { on: "true", off: "false", some: "mixed" }[state]);
    else el.removeAttribute("aria-checked");
    el.classList.toggle("not-taken", state === "off");
  }

  #toggle(row: Row & { open: boolean }): HTMLElement {
    const e = h("span", { className: "cmp-toggle" }, row.open ? "▾" : "▸");
    e.dataset.toggle = row.key;
    return e;
  }

  #setOpen(key: string, open: boolean) {
    if (open) this.#closed.delete(key);
    else this.#closed.add(key);
    this.#drawTree();
  }

  // ── selecting ──

  #firstKey(): string | null {
    const { rows } = this.#tree;
    return rows.find((r) => r.change)?.key ?? rows[0]?.key ?? null;
  }

  #indexOf(key: string | null): number {
    return key === null ? -1 : this.#tree.rows.findIndex((r) => r.key === key);
  }

  #markSelected() {
    const rowsEl = this.#rowsEl;
    for (const el of rowsEl.querySelectorAll<HTMLElement>(".cmp-row")) {
      const on = el.dataset.key === this.#selected;
      el.classList.toggle("selected", on);
      el.setAttribute("aria-selected", String(on));
    }
    const i = this.#indexOf(this.#selected);
    if (i >= 0 && this.#list?.row(i)) rowsEl.setAttribute("aria-activedescendant", `${this.options.prefix}-row-${i}`);
    else rowsEl.removeAttribute("aria-activedescendant");
  }

  /** Select the row of a change (`keyOf`); `follow`: the user picked it. */
  select(key: string | null, follow: boolean) {
    // Picked elsewhere while its folder is closed or the filter hides it: show it again.
    if (key !== null && this.#indexOf(key) < 0 && this.#result?.changes.some((c) => keyOf(c) === key)) {
      this.#closed = new Set();
      this.#drawTree();
      if (this.#indexOf(key) < 0) {
        this.#filter = noFilter();
        this.#drawTree();
      }
    }
    this.#selected = key;
    const i = this.#indexOf(key);
    const row = this.#tree.rows[i];
    if (row) {
      this.#list?.row(i, true)?.scrollIntoView({ block: "nearest" });
      this.fill();
    }
    this.#markSelected();
    this.options.picked?.(row ?? null, follow);
    this.#drawDetail();
  }

  #click(ev: MouseEvent) {
    const target = ev.target as HTMLElement;
    const key = target.closest<HTMLElement>(".cmp-row")?.dataset.key;
    if (!key) return;
    this.#rowsEl.focus();
    if (target.dataset.toggle) return this.#setOpen(key, this.#closed.has(key));
    this.select(key, true);
    const row = target.classList.contains("cmp-box") && this.#row(key);
    if (row) this.options.choose?.toggleRow(row);
  }

  #key(ev: KeyboardEvent) {
    if (ev.ctrlKey || ev.metaKey || ev.altKey) return;
    const { rows } = this.#tree;
    const i = this.#indexOf(this.#selected);
    const row = rows[i];
    const page = Math.max(1, Math.floor(this.#rowsEl.clientHeight / ROW_HEIGHT) - 1);
    const to = { ArrowDown: i + 1, ArrowUp: Math.max(0, i - 1), Home: 0, End: rows.length - 1, PageDown: i + page, PageUp: Math.max(0, i - page) }[ev.key];
    if (to !== undefined) {
      const next = rows[Math.min(to, rows.length - 1)];
      if (next) this.select(next.key, true);
    } else if (ev.key === "ArrowRight" && row && row.type !== "object") {
      if (!row.open) this.#setOpen(row.key, true);
      else if (rows[i + 1]?.level > row.level) this.select(rows[i + 1].key, true);
    } else if (ev.key === "ArrowLeft" && row) {
      if (row.type !== "object" && row.open) this.#setOpen(row.key, false);
      else {
        let up = i - 1;
        while (up >= 0 && rows[up].level >= row.level) up--;
        if (up >= 0) this.select(rows[up].key, true);
      }
    } else if (ev.key === " " && row && this.options.choose) {
      if (this.options.choose.row(row)) this.options.choose.toggleRow(row);
    } else if (ev.key === "Enter" && row) this.options.activate?.(row);
    else return;
    ev.preventDefault();
  }

  // ── the fields of the selected object ──

  /** A value in the reader's words. All values become text nodes, never HTML. */
  readonly valueText: CompareTexts["value"] = (f, side) => {
    const v = f[side];
    if (f.field === "stored" || v === null) return "";
    switch (f.field) {
      case "type":
        return typeName(v);
      case "viewpoint":
        return this.options.viewpointName(v);
      case "size":
        return v.replaceAll("-1", t("default"));
      case "image":
        return t("{n} bytes", { n: count(Number(v)) });
      case "attribute":
        return f.key === "accessType" && Object.hasOwn(ACCESS, v) ? ACCESS[v] : v;
      default:
        return v;
    }
  };

  #valueCell(f: FieldDifference, side: "before" | "after"): HTMLElement {
    const v = f[side];
    if (v === null) return h("div", { className: "none" }, t("(none)"));
    if (v === "") return h("div", { className: "none" }, t("(empty)"));
    const text = this.valueText(f, side);
    const cell = h("div", { className: `cmp-value ${side}` }, text.length > TEXT_PART ? `${text.slice(0, TEXT_PART)}…` : text);
    // Two things of one name: the ids tell them apart.
    const id = side === "before" ? f.beforeId : f.afterId;
    if (id && f.before === f.after) cell.append(h("span", { className: "muted" }, ` (${id})`));
    return cell;
  }

  #fieldBox(c: ObjectChange, f: FieldDifference): HTMLInputElement | null {
    const choose = this.options.choose;
    const state = choose?.field(c, f);
    if (!choose || !state) return null;
    const box = h("input", { type: "checkbox" });
    setBox(box, state);
    box.addEventListener("change", () => {
      choose.toggleField(c, f);
      // The table was drawn again: the keyboard stays where it was.
      const same = (tr: HTMLElement) => tr.dataset.field === f.field && (tr.dataset.key ?? "") === (f.key ?? "");
      [...this.#detail.querySelectorAll<HTMLElement>("tbody tr")].find(same)?.querySelector("input")?.focus();
    });
    return box;
  }

  #fieldsTable(c: ObjectChange): HTMLElement {
    const both = c.change === "changed" || c.change === "moved";
    const sidesShown = both ? (["before", "after"] as const) : c.change === "added" ? (["after"] as const) : (["before"] as const);
    const table = h("table", { className: "cmp-fields" });
    const head = table.createTHead().insertRow();
    head.append(
      h("th", { scope: "col" }, t("Field")),
      ...sidesShown.map((s) => h("th", { scope: "col" }, s === "before" ? (this.options.before ?? t("Before")) : this.options.after)),
    );
    const rows = table.createTBody();
    for (const f of c.fields) {
      const tr = rows.insertRow();
      tr.dataset.field = f.field;
      if (f.key) tr.dataset.key = f.key;
      const box = this.#fieldBox(c, f);
      const name = h("th", { scope: "row" }, box ? h("label", {}, box, ` ${fieldName(f)}`) : fieldName(f));
      if (box) tr.classList.toggle("not-taken", !box.checked);
      if (f.aspect !== "meaning") name.append(h("span", { className: "cmp-aspect" }, f.aspect === "layout" ? t("layout") : t("order")));
      tr.append(name);
      if (f.field === "stored")
        tr.append(h("td", { colSpan: sidesShown.length }, t("The content is the same; only the way it is written in the file differs.")));
      else if (f.field === "order" && f.before === f.after)
        tr.append(h("td", { colSpan: sidesShown.length }, t("Objects of the same name follow each other in another order.")));
      else if (f.field === "image" && f.before === f.after) tr.append(h("td", { colSpan: sidesShown.length }, t("Another picture of the same size in bytes.")));
      else if (both && isLong(f)) tr.append(h("td", { colSpan: 2 }, lines(f)));
      else tr.append(...sidesShown.map((s) => h("td", {}, this.#valueCell(f, s))));
    }
    return table;
  }

  #drawDetail() {
    const detail = this.#detail;
    detail.replaceChildren();
    const row = this.selected;
    if (!this.#result || !row) return;
    const c = row.change;
    const title = h("div", { className: "cmp-title" }, sign(c?.change ?? null));
    if (c) {
      const s = stateOf(c);
      const kind = s.kind && c.object !== "folder" && c.object !== "relationship" && c.object !== "connection" ? typeName(s.kind) : OBJECT[c.object];
      title.append(h("strong", {}, nameOf(c)), h("span", { className: "muted" }, `${CHANGE[c.change]} · ${kind}`));
    } else title.append(h("strong", {}, (row.type === "folder" ? row.folder.name : row.type === "view" ? row.view.name : "") || t("(unnamed)")));
    detail.append(title);
    if (c) {
      const { folder, view } = placesOf(this.#result)(stateOf(c));
      const place = [folder, view && t("on {view}", { view })].filter(Boolean).join(" · ");
      if (place) detail.append(h("div", { className: "muted cmp-place" }, place));
    }
    const extras = this.options.extras?.(row);
    if (extras?.actions?.length) detail.append(h("div", { className: "q-actions" }, ...extras.actions));
    detail.append(...(extras?.lines ?? []));
    if (c?.fields.length) detail.append(this.#fieldsTable(c));
    else if (c) detail.append(h("p", { className: "muted" }, t("No further data.")));
    if (row.type === "view" && !(row.view.inBefore && row.view.inAfter))
      detail.append(h("p", { className: "muted" }, t("With {contents}.", { contents: contents(row.view) })));
    else if (row.type !== "object" && row.count)
      detail.append(h("p", { className: "muted" }, row.count === 1 ? t("1 change is in it.") : t("{n} changes are in it.", { n: count(row.count) })));
  }
}

const LONG: ComparedField[] = ["documentation", "purpose", "text", "property", "other"];

/** Long texts are shown once, with the lines that came and went marked. */
const isLong = (f: FieldDifference) =>
  LONG.includes(f.field) && !!f.before && !!f.after && (f.before.includes("\n") || f.after.includes("\n") || f.before.length + f.after.length > 200);

function lines(f: FieldDifference): HTMLElement {
  const box = h("div", { className: "cmp-lines" });
  const cut = (s: string) => (s.length > TEXT_PART ? `${s.slice(0, TEXT_PART)}…` : s);
  for (const l of diffLines(cut(f.before!), cut(f.after!))) {
    const mark = l.mark === "added" ? SIGNS.added : l.mark === "removed" ? SIGNS.removed : " ";
    box.append(h(l.mark === "added" ? "ins" : l.mark === "removed" ? "del" : "div", {}, h("span", { className: "cmp-mark" }, mark), l.text || " "));
  }
  return box;
}
