// History tab (backlog 24): who changed the inspected object, when, and what, field by field with
// the value before and after, read from the transaction log by the core (edit/history.rs). A
// value can be set back (one undo step); a view can be shown as it was after a change. The log
// can be saved next to the model as JSON (`<model>.history.json`).
// Restore rules (24c): the newest change of a field is set back at once, an older one asks first
// and lists the later changes it overwrites; the restore names the version it sets back, and that
// change shows "restored in version N". One value of a change to several objects is not set back
// alone; "created" is never reverted here. The core decides; this module only shows it.

import { dialog } from "./exchange";
import type { Command } from "./generated/Command";
import type { Field } from "./generated/Field";
import type { FieldChange } from "./generated/FieldChange";
import type { HistoryEntry } from "./generated/HistoryEntry";
import { actionLabel, lang, t } from "./i18n";
import { label } from "./palette";

export type { HistoryEntry };

export interface HistoryHandlers {
  /** The entries for the object, newest first; `null` when nothing is open. */
  history(): { id: string; name: string; isView: boolean; entries: HistoryEntry[] } | null;
  /** Run a restore (a `restore` command from the core, naming the version it sets back). */
  restore(command: Command): void;
  /** Undo the user's own change `seq` as a whole; `null` where only the newest change can be undone (no shared model). */
  undoWhole: ((seq: number) => void) | null;
  /** Show the view as it was after `seq`, with `object` picked out. */
  showView(seq: number, object: string | null): void;
  /** Compare the model now with its state after `seq` (story 59). */
  compare(seq: number): void;
  /** Inspect another object (a figure's concept, for instance). */
  open(id: string): void;
  saveLog(): void;
  /** The name to show for an author (a user id in a shared model); `null` = not known. */
  authorName(author: string): string | null;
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
  if (e.kind === "undo") return t("Undo {label}", { label: actionLabel(e.label) });
  if (e.kind === "redo") return t("Redo {label}", { label: actionLabel(e.label) });
  return actionLabel(e.label);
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

/** What a row needs besides its change: the object shown, every entry, and how to pick one out. */
interface Context {
  target: string;
  entries: HistoryEntry[];
  handlers: HistoryHandlers;
  /** Select the entry of version `seq` (a "restored in version N" link). */
  select(seq: number): void;
}

const fieldName = (c: FieldChange) => FIELD[c.field] + (c.key != null ? ` ${c.key}` : "");

/** A link to the entry of version `seq` in this history. */
function versionLink(text: string, seq: number, ctx: Context, action: string): HTMLElement {
  const a = h("a", { href: "#", textContent: text });
  a.dataset.action = action;
  a.dataset.seq = String(seq);
  a.addEventListener("click", (ev) => {
    ev.preventDefault();
    ctx.select(seq);
  });
  return a;
}

const authorOf = (e: HistoryEntry, handlers: HistoryHandlers) => (e.author && handlers.authorName(e.author)) || t("(unknown)");

/**
 * Ask before setting back an older change: the later changes to the same field it overwrites,
 * newest first (the core counts them in `later`; the list comes from the entries shown).
 */
async function confirmOlder(c: FieldChange, entry: HistoryEntry, ctx: Context): Promise<boolean> {
  const field = fieldName(c);
  const same = (d: FieldChange) => d.object === c.object && d.field === c.field && (d.key ?? null) === (c.key ?? null);
  const later = ctx.entries.filter((e) => e.seq > entry.seq && e.changes.some(same));
  const shown = 6;
  const list = h(
    "ul",
    { className: "hist-later" },
    ...later
      .slice(0, shown)
      .map((e) =>
        h(
          "li",
          {},
          h("span", { className: "muted" }, `${t("version {n}", { n: e.seq })} · ${authorOf(e, ctx.handlers)} · ${when(e.time)}: `),
          value(e.changes.find(same)!.after, "after"),
        ),
      ),
  );
  if (later.length > shown) list.append(h("li", { className: "muted" }, t("… and {n} more", { n: later.length - shown })));
  const answer = await dialog(
    t("Restore an older value?"),
    [
      h("p", {}, t("Set {field} back to its value before version {n}:", { field, n: entry.seq }), " ", value(c.before, "restored")),
      h(
        "p",
        {},
        c.later === 1 ? t("This overwrites 1 later change to {field}:", { field }) : t("This overwrites {n} later changes to {field}:", { n: c.later, field }),
      ),
      list,
      h("p", { className: "note" }, t("The later changes stay in the history. The restore is one new change; Undo takes it back.")),
    ],
    [
      { label: t("Cancel"), value: "cancel" },
      { label: t("Restore"), value: "restore", primary: true },
    ],
    "restore-older-dialog",
  );
  return answer === "restore";
}

function changeRow(c: FieldChange, entry: HistoryEntry, ctx: Context): HTMLElement {
  const { target, handlers } = ctx;
  const field = fieldName(c);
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
  if (c.restoredIn != null) {
    const mark = h("span", { className: "hist-restored" }, versionLink(t("restored in version {n}", { n: c.restoredIn }), c.restoredIn, ctx, "restored-in"));
    actions.append(mark);
  }
  if (c.restore) {
    const b = h("button", { className: "icon-btn", textContent: t("Restore") });
    b.dataset.action = "restore";
    b.dataset.later = String(c.later);
    b.title =
      c.later === 0
        ? t("Set the value before this change again")
        : t("Set the value before this change again; asks first, as {n} later changes are overwritten", { n: c.later });
    const command = c.restore;
    b.addEventListener("click", async () => {
      if (c.later === 0 || (await confirmOlder(c, entry, ctx))) handlers.restore(command);
    });
    actions.append(b);
  } else if (c.wholeChangeOnly) {
    const b = h("button", { className: "icon-btn", textContent: t("Restore"), disabled: true });
    b.dataset.action = "restore";
    b.title = t("Part of a change to several objects: one value is not set back alone");
    actions.append(b);
  }
  const row = h("tr", {}, what, change, actions);
  row.dataset.seq = String(entry.seq);
  row.dataset.field = c.field;
  row.dataset.group = GROUP_OF[c.field];
  row.dataset.text = [c.objectName, c.key, c.before, c.after].join("\n").toLowerCase();
  return row;
}

/** Draw the History tab; `selected`: the version whose entry is picked out (a link followed). */
export function renderHistory(host: HTMLElement, handlers: HistoryHandlers, selected?: number) {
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
  const select = (seq: number) => {
    const body = [...table.tBodies].find((b) => b.dataset.seq === String(seq));
    if (!body) return;
    if (body.hidden) {
      // Hidden by the filter: show everything again, then pick it out.
      filter.off.clear();
      filter.text = "";
      filter.undo = true;
      renderHistory(host, handlers, seq);
      return;
    }
    for (const b of table.tBodies) {
      b.classList.toggle("selected", b === body);
      if (b === body) b.setAttribute("aria-current", "true");
      else b.removeAttribute("aria-current");
    }
    body.scrollIntoView({ block: "center" });
  };
  const ctx: Context = { target: shown.id, entries: shown.entries, handlers, select };
  for (const e of shown.entries) {
    const meta = h("td", { colSpan: 3 });
    meta.append(
      h("strong", {}, kindLabel(e)),
      h("span", { className: "muted" }, ` · ${authorOf(e, handlers)} · ${when(e.time)} · ${t("version {n}", { n: e.seq })}`),
    );
    if (e.restores != null) {
      meta.append(h("span", { className: "muted" }, " · "), versionLink(t("restores version {n}", { n: e.restores }), e.restores, ctx, "restores"));
    }
    if (shown.isView) {
      const b = h("button", { className: "icon-btn", textContent: t("Show View as It Was") });
      b.dataset.action = "show-view";
      b.title = t("The view as it was after this change");
      const object = e.changes.find((c) => c.object !== shown.id)?.object ?? null;
      b.addEventListener("click", () => handlers.showView(e.seq, object));
      meta.append(" ", b);
    }
    const compare = h("button", { className: "icon-btn", textContent: t("Compare with Now") });
    compare.dataset.action = "compare";
    compare.title = t("What changed in the whole model since this version");
    compare.addEventListener("click", () => handlers.compare(e.seq));
    meta.append(" ", compare);
    if (e.undoable && handlers.undoWhole) {
      const undo = h("button", { className: "icon-btn", textContent: t("Undo Whole Change") });
      undo.dataset.action = "undo-whole";
      undo.title = t("Take back everything this change did, also to other objects");
      undo.addEventListener("click", () => handlers.undoWhole?.(e.seq));
      meta.append(" ", undo);
    }
    const head = h("tr", { className: "hist-entry" }, meta);
    head.dataset.seq = String(e.seq);
    const body = h("tbody", {}, head, ...e.changes.map((c) => changeRow(c, e, ctx)));
    body.dataset.kind = e.kind;
    body.dataset.seq = String(e.seq);
    table.append(body);
  }
  apply();
  host.replaceChildren(h("div", { className: "hist-top" }, top, bar), table, empty);
  if (selected != null) select(selected);
}
