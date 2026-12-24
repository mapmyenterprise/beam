// What the Compare tab (story 59) works out without a page: the changes as rows of a tree by folder and
// view, the filter, the marks of a view's figures, documentation line by line, and the table for the
// CSV export. The comparison itself comes from the core (crates/archimate-core/src/compare.rs).

import type { ComparedFolder } from "./generated/ComparedFolder";
import type { ComparedKind } from "./generated/ComparedKind";
import type { ComparedView } from "./generated/ComparedView";
import type { Comparison } from "./generated/Comparison";
import type { ObjectChange } from "./generated/ObjectChange";
import type { ObjectChangeKind } from "./generated/ObjectChangeKind";
import type { ObjectState } from "./generated/ObjectState";

export const CHANGES: ObjectChangeKind[] = ["added", "removed", "changed", "moved"];
/** The sign of each kind of change: what tells them apart without colour. */
export const SIGNS: Record<ObjectChangeKind, string> = { added: "+", removed: "−", changed: "≠", moved: "→" };

/** The sorts of object the filter offers, and what belongs to each. */
export type ObjectGroup = "elements" | "relationships" | "views" | "structure";
export const GROUP_OF: Record<ComparedKind, ObjectGroup> = {
  element: "elements",
  relationship: "relationships",
  view: "views",
  figure: "views",
  connection: "views",
  model: "structure",
  folder: "structure",
  other: "structure",
};

export interface CompareFilter {
  /** Kinds of change that are hidden. */
  off: Set<ObjectChangeKind>;
  /** `""`: all objects. */
  group: ObjectGroup | "";
  /** Hide what only differs in layout or order. */
  hideLayout: boolean;
  text: string;
}

export const noFilter = (): CompareFilter => ({ off: new Set(), group: "", hideLayout: false, text: "" });

/** The state to show: as it is now, a removed object as it was. */
export const stateOf = (c: ObjectChange): ObjectState => (c.after ?? c.before)!;

/** Is the change among those the filter lets through, whatever its kind of change? */
function passes(c: ObjectChange, f: CompareFilter): boolean {
  if (f.group && GROUP_OF[c.object] !== f.group) return false;
  if (f.hideLayout && c.aspect !== "meaning") return false;
  const needle = f.text.trim().toLowerCase();
  if (!needle) return true;
  return [c.before, c.after].some((s) => s && [s.name, s.kind, ...(s.ends ?? [])].some((v) => v?.toLowerCase().includes(needle)));
}

/**
 * A line of the tree. `count`: changes below a folder or view; with its own change they are
 * `shown[from]` to `shown[to - 1]` of the `Rows`, also while it is closed.
 */
export type Row = { key: string; level: number } & (
  | { type: "folder"; folder: ComparedFolder; change: ObjectChange | null; count: number; open: boolean; from: number; to: number }
  | { type: "view"; view: ComparedView; change: ObjectChange | null; count: number; open: boolean; from: number; to: number }
  | { type: "object"; change: ObjectChange }
);

export interface Rows {
  rows: Row[];
  /** The changes shown, in the order of the tree (also those in closed folders). */
  shown: ObjectChange[];
  /** How many changes of each kind the rest of the filter lets through. */
  tally: Record<ObjectChangeKind, number>;
}

/** Names a change's row; stays the same when the comparison runs again. */
export const keyOf = (c: ObjectChange) => `${c.object}:${c.id}`;

/** The changes as a tree: folders with what is in them, views with their figures and connections. */
export function buildRows(c: Comparison, filter: CompareFilter, closed: ReadonlySet<string>): Rows {
  const tally: Rows["tally"] = { added: 0, removed: 0, changed: 0, moved: 0 };
  const top: ObjectChange[] = [];
  /** Changes and views directly in a folder, in the comparison's order. */
  const inFolder = new Map<string, (ObjectChange | ComparedView)[]>();
  const onView = new Map<string, ObjectChange[]>();
  const own = new Map<string, ObjectChange>();
  const push = <T>(map: Map<string, T[]>, key: string, value: T) => {
    const list = map.get(key);
    if (list) list.push(value);
    else map.set(key, [value]);
  };
  for (const change of c.changes) {
    if (!passes(change, filter)) continue;
    tally[change.change]++;
    if (filter.off.has(change.change)) continue;
    const { view, folder } = stateOf(change);
    if (change.object === "folder" || change.object === "view") own.set(keyOf(change), change);
    else if (view) push(onView, view, change);
    else if (folder) push(inFolder, folder, change);
    else top.push(change);
  }
  for (const v of c.views) if (v.folder && (onView.has(v.id) || own.has(`view:${v.id}`))) push(inFolder, v.folder, v);

  const children = new Map<string | null, ComparedFolder[]>();
  for (const f of c.folders) {
    const list = children.get(f.parent);
    if (list) list.push(f);
    else children.set(f.parent, [f]);
  }
  const rows: Row[] = [];
  const shown: ObjectChange[] = [];
  const object = (change: ObjectChange, level: number, out: Row[]) => {
    out.push({ type: "object", key: keyOf(change), level, change });
    shown.push(change);
  };
  for (const change of top) object(change, 1, rows);

  const viewRows = (view: ComparedView, level: number, out: Row[]): number => {
    const key = `view:${view.id}`;
    const change = own.get(key) ?? null;
    const figures = onView.get(view.id) ?? [];
    const open = !closed.has(key);
    const from = shown.length;
    out.push({ type: "view", key, level, view, change, count: figures.length, open, from, to: from + figures.length + (change ? 1 : 0) });
    if (change) shown.push(change);
    const below: Row[] = [];
    for (const f of figures) object(f, level + 1, below);
    if (open) append(out, below);
    return figures.length + (change ? 1 : 0);
  };
  /** Adds a folder with what is in it, unless nothing is; gives the number of changes. */
  const folderRows = (folder: ComparedFolder, level: number, out: Row[]): number => {
    const key = `folder:${folder.id}`;
    const change = own.get(key) ?? null;
    const at = shown.length;
    if (change) shown.push(change);
    const below: Row[] = [];
    let count = 0;
    for (const sub of children.get(folder.id) ?? []) count += folderRows(sub, level + 1, below);
    for (const item of inFolder.get(folder.id) ?? []) {
      if ("change" in item) {
        object(item, level + 1, below);
        count++;
      } else count += viewRows(item, level + 1, below);
    }
    if (!change && !count) {
      shown.length = at;
      return 0;
    }
    const open = !closed.has(key);
    out.push({ type: "folder", key, level, folder, change, count, open, from: at, to: shown.length });
    if (open) append(out, below);
    return count + (change ? 1 : 0);
  };
  for (const f of children.get(null) ?? []) folderRows(f, 1, rows);
  return { rows, shown, tally };
}

/** `push(...many)` ends at the engine's limit of arguments. */
function append<T>(to: T[], from: T[]) {
  for (const x of from) to.push(x);
}

/** The change a row stands for, if any. */
export const changeOf = (row: Row): ObjectChange | null => row.change;

/**
 * The marks of a view: by the id of a figure or connection its own change; by the id of a concept a
 * change of what it says, which its figures show.
 */
export function marksOf(c: Comparison, view: string): { own: Map<string, ObjectChange>; concepts: Map<string, ObjectChange> } {
  const own = new Map<string, ObjectChange>();
  const concepts = new Map<string, ObjectChange>();
  for (const change of c.changes) {
    if (change.object === "figure" || change.object === "connection") {
      if (change.before?.view === view || change.after?.view === view) own.set(change.id, change);
    } else if ((change.object === "element" || change.object === "relationship") && change.change === "changed" && change.aspect === "meaning")
      concepts.set(change.id, change);
  }
  return { own, concepts };
}

// ── texts line by line ──

export interface TextLine {
  mark: "same" | "added" | "removed";
  text: string;
}

/** Lines compared with each other at most (the product of both sides); beyond, the texts are just listed. */
const LINE_WORK = 4_000_000;

/** The lines of two texts, with those that came and went marked (the longest common part stays). */
export function diffLines(before: string, after: string): TextLine[] {
  const [a, b] = [before.split(/\r?\n/), after.split(/\r?\n/)];
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  let end = 0;
  while (end < a.length - start && end < b.length - start && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
  const [x, y] = [a.slice(start, a.length - end), b.slice(start, b.length - end)];
  const lines = (list: string[], mark: TextLine["mark"]) => list.map((text) => ({ mark, text }));
  const out = lines(a.slice(0, start), "same");
  if (x.length * y.length > LINE_WORK) append(out, [...lines(x, "removed"), ...lines(y, "added")]);
  else {
    // common[i][j]: the length of the longest common part of x from i and y from j.
    const width = y.length + 1;
    const common = new Uint32Array((x.length + 1) * width);
    for (let i = x.length - 1; i >= 0; i--)
      for (let j = y.length - 1; j >= 0; j--)
        common[i * width + j] = x[i] === y[j] ? common[(i + 1) * width + j + 1] + 1 : Math.max(common[(i + 1) * width + j], common[i * width + j + 1]);
    let [i, j] = [0, 0];
    while (i < x.length || j < y.length) {
      if (i < x.length && j < y.length && x[i] === y[j]) {
        out.push({ mark: "same", text: x[i++] });
        j++;
      } else if (j >= y.length || (i < x.length && common[(i + 1) * width + j] >= common[i * width + j + 1])) out.push({ mark: "removed", text: x[i++] });
      else out.push({ mark: "added", text: y[j++] });
    }
  }
  append(out, lines(a.slice(a.length - end), "same"));
  return out;
}

// ── export ──

/** What the table needs in the reader's language. */
export interface CompareTexts {
  object(kind: ComparedKind): string;
  change(kind: ObjectChangeKind): string;
  type(kind: string): string;
  field(f: ObjectChange["fields"][number]): string;
  value(f: ObjectChange["fields"][number], side: "before" | "after"): string;
}

/** Where an object is, as names: the path of its folder, and its view for a figure or connection. */
export function placesOf(c: Comparison): (s: ObjectState) => { folder: string; view: string } {
  const folders = new Map(c.folders.map((f) => [f.id, f]));
  const views = new Map(c.views.map((v) => [v.id, v]));
  return (s) => {
    const names: string[] = [];
    for (let f = s.folder ? folders.get(s.folder) : undefined; f; f = f.parent ? folders.get(f.parent) : undefined) names.unshift(f.name ?? "");
    return { folder: names.join(" / "), view: s.view ? (views.get(s.view)?.name ?? "") : "" };
  };
}

/** One row per field that differs; an object without any still has its row. */
export function tableRows(c: Comparison, shown: ObjectChange[], texts: CompareTexts): string[][] {
  const placeOf = placesOf(c);
  return shown.flatMap((change) => {
    const s = stateOf(change);
    const { folder, view } = placeOf(s);
    const place = [folder, view];
    const head = [texts.change(change.change), texts.object(change.object), s.kind ? texts.type(s.kind) : "", s.name ?? "", change.id, ...place];
    if (!change.fields.length) return [[...head, "", "", ""]];
    return change.fields.map((f) => [...head, texts.field(f), texts.value(f, "before"), texts.value(f, "after")]);
  });
}
