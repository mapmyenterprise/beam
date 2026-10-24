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
  const head = h("div", { className: "hist-head" }, title, save);
  if (!shown) {
    host.replaceChildren(head, h("p", { className: "hint" }, t("Nothing selected.")));
    return;
  }
  if (shown.entries.length === 0) {
    host.replaceChildren(head, h("p", { className: "hint" }, t("No changes to it since the model was opened.")));
    return;
  }
  const table = h("table", { className: "hist-table" });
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
    table.append(body);
  }
  host.replaceChildren(head, table);
}
