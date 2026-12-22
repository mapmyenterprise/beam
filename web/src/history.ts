// History tab (backlog 24): who changed the inspected object, when, and what, field by field with
// the value before and after, read from the transaction log by the core (edit/history.rs). A
// value can be set back (one undo step); a view can be shown as it was after a change. The log
// can be saved next to the model as JSON (`<model>.history.json`).

import type { Command } from "./generated/Command";
import type { Field } from "./generated/Field";
import type { FieldChange } from "./generated/FieldChange";
import type { HistoryEntry } from "./generated/HistoryEntry";
import { lang, t } from "./i18n";
import { label } from "./palette";

export type { HistoryEntry };

export interface HistoryHandlers {
  /** The entries for the object, newest first; `null` when nothing is open. */
  history(): { id: string; name: string; isView: boolean; entries: HistoryEntry[] } | null;
  restore(command: Command): void;
  /** Show the view as it was after `seq`, with `object` picked out. */
  showView(seq: number, object: string | null): void;
  /** Inspect another object (a figure's concept, for instance). */
  open(id: string): void;
  saveLog(): void;
}

function h<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...children: (Node | string)[]) {
  const e = document.createElement(tag);
  Object.assign(e, props);
  e.append(...children);
  return e;
}

const FIELD: Record<Field, string> = {
  created: t("Created"),
  deleted: t("Deleted"),
  added: t("Added"),
  removed: t("Removed"),
  name: t("Name"),
  documentation: t("Documentation"),
  purpose: t("Purpose"),
  viewpoint: t("Viewpoint"),
  text: t("Text"),
  property: t("Property"),
  bounds: t("Position and size"),
  bendpoints: t("Bendpoints"),
  attribute: t("Attribute"),
  feature: t("Feature"),
  source: t("Source"),
  target: t("Target"),
  folder: t("Folder"),
  parent: t("Placed in"),
  specialization: t("Specialization"),
  image: t("Image"),
  version: t("Version"),
  other: t("Other parts"),
};

/** Kinds of change the filter tells apart; each field belongs to one. */
type Group = "structure" | "content" | "properties" | "layout" | "other";

const GROUP_OF: Record<Field, Group> = {
  created: "structure",
  deleted: "structure",
  added: "structure",
  removed: "structure",
  folder: "structure",
  source: "structure",
  target: "structure",
  name: "content",
  documentation: "content",
  purpose: "content",
  viewpoint: "content",
  text: "content",
  specialization: "content",
  image: "content",
  property: "properties",
  attribute: "properties",
  feature: "properties",
  bounds: "layout",
  bendpoints: "layout",
  parent: "layout",
  version: "other",
  other: "other",
};

const GROUPS: [Group, string, string][] = [
  ["structure", t("Structure"), t("Created, deleted, added, removed, moved to another folder, reconnected")],
  ["content", t("Text"), t("Name, documentation, purpose, viewpoint, note text, specialization, image")],
  ["properties", t("Properties"), t("Properties, attributes and appearance")],
  ["layout", t("Layout"), t("Position, size, bendpoints, placed in another figure")],
  ["other", t("Others"), t("Changes without a field of their own")],
];

/** The filter outlives a re-render (another selection, a new change); it is not saved. */
const filter = { off: new Set<Group>(), text: "", undo: true };

function kindLabel(e: HistoryEntry): string {
  if (e.kind === "undo") return t("Undo {label}", { label: e.label });
  if (e.kind === "redo") return t("Redo {label}", { label: e.label });
  return e.label;
}

const when = (ms: number) => (ms ? new Date(ms).toLocaleString(lang) : t("(no time)"));

/** A value as text: empty and unset differ (an empty name, no documentation). */
function value(v: string | null, cls: string): HTMLElement {
  // An unset value arrives from the core as `undefined` (serde-wasm-bindgen), typed `null`.
  if (v == null) return h("span", { className: `hist-value none ${cls}` }, t("(none)"));
  if (v === "") return h("span", { className: `hist-value none ${cls}` }, t("(empty)"));
  const short = v.length > 120 ? v.slice(0, 117) + "…" : v;
  return h("span", { className: `hist-value ${cls}`, title: v }, short);
}

function changeRow(c: FieldChange, entry: HistoryEntry, target: string, handlers: HistoryHandlers): HTMLElement {
  const field = FIELD[c.field] + (c.key != null ? ` ${c.key}` : "");
  const what = h("td", { className: "hist-field" });
  if (c.object !== target) {
    // Unnamed: its type, as the model tree shows it ("(Access)").
    const kind = c.objectKind === "DiagramModelConnection" ? t("Connection") : c.objectKind && label(c.objectKind);
    const name = c.objectName || (kind ? `(${kind})` : t("(unnamed)"));
    const link = h("a", { href: "#", textContent: name });
    link.addEventListener("click", (ev) => {
      ev.preventDefault();
      handlers.open(c.object);
    });
    what.append(link, " · ");
  }
  what.append(field);
  const change = h("td", { className: "hist-change" });
  // A figure created or deleted on a view is named in the first column already.
  const figureCreatedOrDeleted = (c.field === "created" || c.field === "deleted") && c.object !== target;
  if (figureCreatedOrDeleted || c.field === "other") {
    // Nothing to show beside it.
  } else if (c.field === "created" || c.field === "added") change.append(value(c.after, "after"));
  else if (c.field === "deleted" || c.field === "removed") change.append(value(c.before, "before"));
  else change.append(value(c.before, "before"), h("span", { className: "muted" }, " → "), value(c.after, "after"));
  const actions = h("td", { className: "hist-actions" });
  if (c.restore) {
    const b = h("button", { className: "icon-btn", textContent: t("Restore") });
    b.dataset.action = "restore";
    b.title = t("Set the value before this change again");
    const command = c.restore;
    b.addEventListener("click", () => handlers.restore(command));
    actions.append(b);
  }
  const row = h("tr", {}, what, change, actions);
  row.dataset.seq = String(entry.seq);
  row.dataset.field = c.field;
  row.dataset.group = GROUP_OF[c.field];
  row.dataset.text = [c.objectName, c.key, c.before, c.after].join("\n").toLowerCase();
  return row;
}

export function renderHistory(host: HTMLElement, handlers: HistoryHandlers) {
  const shown = handlers.history();
  const save = h("button", { textContent: t("Save History…") });
  save.dataset.action = "save-history";
  save.title = t("Save the change log next to the model, as JSON");
  save.disabled = shown === null;
  save.addEventListener("click", () => handlers.saveLog());
  const title = h("div", { className: "insp-title" }, shown ? t("History of {name}", { name: shown.name }) : t("History"));
  const top = h("div", { className: "hist-head" }, title, save);
  if (!shown) {
    host.replaceChildren(top, h("p", { className: "hint" }, t("Nothing selected.")));
    return;
  }
  if (shown.entries.length === 0) {
    host.replaceChildren(top, h("p", { className: "hint" }, t("No changes to it since the model was opened.")));
    return;
  }
  const table = h("table", { className: "hist-table" });
  const count = h("span", { className: "hist-count" });
  const empty = h("p", { className: "hint", hidden: true }, t("No change matches the filter."));
  const apply = () => {
    const needle = filter.text.trim().toLowerCase();
    let shownEntries = 0;
    for (const body of table.tBodies) {
      const [head, ...changes] = [...body.rows];
      const undoRedo = body.dataset.kind === "undo" || body.dataset.kind === "redo";
      const metaHit = needle !== "" && head.textContent!.toLowerCase().includes(needle);
      let any = false;
      for (const r of changes) {
        const on = !filter.off.has(r.dataset.group as Group) && (needle === "" || metaHit || r.dataset.text!.includes(needle));
        r.hidden = !on;
        any ||= on;
      }
      body.hidden = !any || (undoRedo && !filter.undo);
      if (!body.hidden) shownEntries++;
    }
    const total = shown.entries.length;
    count.textContent = shownEntries === total ? t("{n} changes", { n: total }) : t("{n} of {total} changes", { n: shownEntries, total });
    empty.hidden = shownEntries > 0;
  };
  const present = new Map<Group, number>();
  for (const e of shown.entries) for (const g of new Set(e.changes.map((c) => GROUP_OF[c.field]))) present.set(g, (present.get(g) ?? 0) + 1);
  const bar = h("div", { className: "hist-filter", role: "group", ariaLabel: t("Filter changes") });
  for (const [g, name, tip] of GROUPS) {
    const n = present.get(g);
    if (!n) continue;
    const b = h("button", { title: tip }, name, h("span", { className: "n" }, String(n)));
    b.dataset.group = g;
    b.setAttribute("aria-pressed", String(!filter.off.has(g)));
    b.addEventListener("click", () => {
      if (filter.off.has(g)) filter.off.delete(g);
      else filter.off.add(g);
      b.setAttribute("aria-pressed", String(!filter.off.has(g)));
      apply();
    });
    bar.append(b);
  }
  if (shown.entries.some((e) => e.kind === "undo" || e.kind === "redo")) {
    const b = h("button", { title: t("Show the steps that undid or redid a change") }, t("Undo and redo"));
    b.dataset.group = "undo";
    b.setAttribute("aria-pressed", String(filter.undo));
    b.addEventListener("click", () => {
      filter.undo = !filter.undo;
      b.setAttribute("aria-pressed", String(filter.undo));
      apply();
    });
    bar.append(b);
  }
  const search = h("input", { type: "search", placeholder: t("Search values…"), value: filter.text });
  search.dataset.action = "history-search";
  search.addEventListener("input", () => {
    filter.text = search.value;
    apply();
  });
  bar.append(count, search);
  for (const e of shown.entries) {
    const meta = h("td", { colSpan: 3 });
    meta.append(
      h("strong", {}, kindLabel(e)),
      h("span", { className: "muted" }, ` · ${e.author || t("(unknown)")} · ${when(e.time)} · ${t("version {n}", { n: e.seq })}`),
    );
    if (shown.isView) {
      const b = h("button", { className: "icon-btn", textContent: t("Show View as It Was") });
      b.dataset.action = "show-view";
      b.title = t("The view as it was after this change");
      const object = e.changes.find((c) => c.object !== shown.id)?.object ?? null;
      b.addEventListener("click", () => handlers.showView(e.seq, object));
      meta.append(" ", b);
    }
    const head = h("tr", { className: "hist-entry" }, meta);
    head.dataset.seq = String(e.seq);
    const body = h("tbody", {}, head, ...e.changes.map((c) => changeRow(c, e, shown.id, handlers)));
    body.dataset.kind = e.kind;
    table.append(body);
  }
  apply();
  host.replaceChildren(h("div", { className: "hist-top" }, top, bar), table, empty);
}
