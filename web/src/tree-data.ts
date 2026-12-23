// What the model tree shows, without the DOM (story 54). The folders are all known; the concepts and
// views in a folder are fetched from the core when they are first needed (the folder is shown, a
// key steps into it, a range crosses it), sorted once in Archi's order (tree-model.ts) and then
// kept up to date change by change. So opening, editing and stepping cost what is shown, not what
// the model holds. Tested against the whole tree in web/unit/tree-data.test.mjs.

import type { TreeRow } from "./generated/TreeRow";
import type { Collation, SortKey } from "./tree-model";

/** What the tree reads from the core (`ArchiModel`); rows come as JSON text. */
export interface TreeSource {
  treeFolders(): string;
  treeItems(folder: string): string;
  treeViews(): string;
  treeRows(ids: string[]): string;
  treeAffected(ids: string[]): string;
  treePosition(id: string): number | undefined;
  treeHasExpressions(): boolean;
}

/** A loaded concept or view. */
export interface Entry {
  row: TreeRow;
  key: SortKey;
}

interface FolderNode {
  row: TreeRow;
  key: SortKey;
  /** The folders in it, in tree order. */
  folders: string[];
  /** Its concepts and views in tree order; `null` until they are needed. */
  items: Entry[] | null;
}

/** A change to a loaded folder's list; to be applied in order. */
export type ItemEdit = { type: "remove"; at: number } | { type: "insert" | "replace"; at: number; row: TreeRow };

export interface TreeEdits {
  /** Folders were added, removed, moved, renamed, or hold another number of rows. */
  folders: boolean;
  /** Per loaded folder. */
  items: Map<string, ItemEdit[]>;
}

const parse = (json: string) => JSON.parse(json) as TreeRow[];

export class TreeData {
  /** The model's id: the row above the folders. */
  root: string | null = null;
  /** The top-level folders. */
  tops: string[] = [];
  /** Every view's row. */
  views = new Map<string, TreeRow>();
  /** A folder has a label expression: a row's text can then depend on anything in the model. */
  expressions = false;
  /** Concepts and views in the model. */
  total = 0;
  #source: TreeSource | null = null;
  #folders = new Map<string, FolderNode>();
  #loaded = new Map<string, Entry>();

  // Declared apart: Node's type stripping (unit tests) knows no parameter properties.
  private readonly collation: Collation;

  constructor(collation: Collation) {
    this.collation = collation;
  }

  /** Read the tree of `source` from scratch. */
  open(source: TreeSource, root: string) {
    this.#source = source;
    this.root = root;
    this.#folders.clear();
    this.#loaded.clear();
    this.expressions = source.treeHasExpressions();
    this.views = new Map(parse(source.treeViews()).map((r) => [r.id, r]));
    this.#readFolders();
  }

  // ── rows ──

  /** The row of a folder, concept or view, loaded or not; `null` if there is none. */
  row(id: string): TreeRow | null {
    return this.#folders.get(id)?.row ?? this.#loaded.get(id)?.row ?? this.views.get(id) ?? this.rows([id])[0] ?? null;
  }

  /** The rows of those of `ids` that are folders, concepts or views, in the order of `ids`. */
  rows(ids: string[]): TreeRow[] {
    return ids.length && this.#source ? parse(this.#source.treeRows(ids)) : [];
  }

  /** Those of `ids` that are a row of the tree. */
  existing(ids: string[]): Set<string> {
    const known = (id: string) => id === this.root || this.#folders.has(id) || this.#loaded.has(id) || this.views.has(id);
    const others = new Set(this.rows(ids.filter((id) => !known(id))).map((r) => r.id));
    return new Set(ids.filter((id) => known(id) || others.has(id)));
  }

  isFolder(id: string): boolean {
    return this.#folders.has(id);
  }

  /** The folders above a folder, concept or view, the nearest first. */
  above(id: string): string[] {
    const out: string[] = [];
    for (let p = this.row(id)?.parent; p; p = this.#folders.get(p)?.row.parent) out.push(p);
    return out;
  }

  /** The folders directly in a folder (`null`: the top-level ones). */
  foldersIn(id: string | null): string[] {
    return id === null ? this.tops : (this.#folders.get(id)?.folders ?? []);
  }

  /** A folder and every folder below it (`null`: all folders), a folder before those in it. */
  branch(id: string | null, out: string[] = []): string[] {
    if (id !== null) out.push(id);
    for (const f of this.foldersIn(id)) this.branch(f, out);
    return out;
  }

  /** How many concepts and views are directly in a folder. */
  itemCount(folder: string): number {
    const f = this.#folders.get(folder);
    return f ? f.row.count - f.folders.length : 0;
  }

  isLoaded(folder: string): boolean {
    return !!this.#folders.get(folder)?.items;
  }

  /** The concepts and views directly in a folder in tree order; fetched the first time. */
  items(folder: string): Entry[] {
    const f = this.#folders.get(folder);
    if (!f || !this.#source) return [];
    if (!f.items) {
      f.items = parse(this.#source.treeItems(folder)).map((row) => this.#entry(row));
      // Stable: equal labels keep the model's order, as in Archi.
      f.items.sort((a, b) => this.collation.compareKeys(a.key, b.key));
      for (const e of f.items) this.#loaded.set(e.row.id, e);
    }
    return f.items;
  }

  /** Position of a concept or view in its folder's list. */
  index(row: TreeRow): number {
    const list = this.items(row.parent!);
    const e = this.#loaded.get(row.id);
    return e ? list.indexOf(e) : -1;
  }

  /** The first view of the tree, top down. */
  firstView(): string | null {
    const byFolder = new Map<string, TreeRow[]>();
    for (const v of this.views.values()) byFolder.set(v.parent!, [...(byFolder.get(v.parent!) ?? []), v]);
    for (const f of this.#foldersBottomUp(null)) {
      const views = byFolder.get(f);
      if (views) return this.#sortRows(views)[0].id;
    }
    return null;
  }

  // ── rows in the order they are shown ──

  /** The rows shown from top to bottom: the model, then every row whose folders are all open. */
  visible(isOpen: (folder: string) => boolean): string[] {
    return [...this.#walk(isOpen, () => true)];
  }

  /** The rows shown from `a` to `b` (either order); `null` if one of them is not shown. */
  range(a: string, b: string, isOpen: (folder: string) => boolean): string[] | null {
    const ends = [a, b].map((id) => (id === this.root ? id : this.row(id)?.parent));
    const out: string[] = [];
    let started = false;
    // Folders before the range need not be loaded.
    for (const id of this.#walk(isOpen, (f) => started || ends.includes(f))) {
      const end = id === a || id === b;
      if (started || end) out.push(id);
      if (end && (started || a === b)) return out;
      started ||= end;
    }
    return null;
  }

  /**
   * The row shown after (`delta` 1) or before (-1) row `id`; `Infinity` and `-Infinity` give the
   * last and the first row. The row itself at the ends, the first row if `id` is not shown.
   */
  neighbour(id: string | null, delta: number, isOpen: (folder: string) => boolean): string | null {
    if (delta === -Infinity || !id || !this.#isShown(id, isOpen)) return delta === Infinity ? this.#last(isOpen) : this.root;
    if (delta === Infinity) return this.#last(isOpen);
    return (delta > 0 ? this.#next(id, isOpen) : this.#previous(id, isOpen)) ?? id;
  }

  /**
   * The rows above `id` that Archi tries after deleting it: the ones before it in its folder,
   * nearest first, then the folders above, then the model.
   */
  before(id: string): string[] {
    const row = this.row(id);
    if (!row) return [];
    const siblings = this.foldersIn(row.parent);
    const out =
      row.kind === "folder"
        ? siblings.slice(0, siblings.indexOf(id)).reverse()
        : [...siblings, ...this.items(row.parent!).map((e) => e.row.id)].slice(0, siblings.length + this.index(row)).reverse();
    out.push(...this.above(id));
    if (this.root) out.push(this.root);
    return out;
  }

  /** `ids` from top to bottom of the tree, open or not; ids without a row are left out. */
  sorted(ids: string[]): string[] {
    const wanted = new Set(ids);
    const byFolder = new Map<string, TreeRow[]>();
    for (const r of this.rows([...wanted].filter((id) => !this.#folders.has(id)))) {
      const list = byFolder.get(r.parent!);
      if (list) list.push(r);
      else byFolder.set(r.parent!, [r]);
    }
    const out: string[] = [];
    if (this.root && wanted.has(this.root)) out.push(this.root);
    const level = (folders: string[]) => {
      for (const id of folders) {
        if (wanted.has(id)) out.push(id);
        level(this.#folders.get(id)!.folders);
        for (const r of this.#sortRows(byFolder.get(id) ?? [])) out.push(r.id);
      }
    };
    level(this.tops);
    return out;
  }

  #sortRows(rows: TreeRow[]): TreeRow[] {
    const entries = rows.map((row) => this.#entry(row));
    return entries.sort((a, b) => this.collation.compareKeys(a.key, b.key) || a.row.at - b.row.at).map((e) => e.row);
  }

  #entry(row: TreeRow): Entry {
    return { row, key: this.collation.key(row.label) };
  }

  /** Every folder after the folders in it: the order in which the tree lists their own rows. */
  *#foldersBottomUp(id: string | null): Iterable<string> {
    for (const f of this.foldersIn(id)) yield* this.#foldersBottomUp(f);
    if (id !== null) yield id;
  }

  *#walk(isOpen: (folder: string) => boolean, enter: (folder: string) => boolean): Iterable<string> {
    if (this.root) yield this.root;
    for (const f of this.tops) yield* this.#walkFolder(f, isOpen, enter);
  }

  *#walkFolder(id: string, isOpen: (folder: string) => boolean, enter: (folder: string) => boolean): Iterable<string> {
    yield id;
    if (!isOpen(id)) return;
    for (const f of this.foldersIn(id)) yield* this.#walkFolder(f, isOpen, enter);
    if (enter(id)) for (const e of this.items(id)) yield e.row.id;
  }

  #isShown(id: string, isOpen: (folder: string) => boolean): boolean {
    return id === this.root || (!!this.row(id) && this.above(id).every(isOpen));
  }

  #next(id: string, isOpen: (folder: string) => boolean): string | null {
    if (id === this.root) return this.tops[0] ?? null;
    const row = this.row(id)!;
    if (row.kind === "folder") {
      if (isOpen(id)) {
        const inside = this.foldersIn(id)[0] ?? this.items(id)[0]?.row.id;
        if (inside) return inside;
      }
      return this.#afterFolder(id);
    }
    return this.items(row.parent!)[this.index(row) + 1]?.row.id ?? this.#afterFolder(row.parent!);
  }

  /** The row after everything in folder `id`. */
  #afterFolder(id: string): string | null {
    const parent = this.#folders.get(id)!.row.parent;
    const siblings = this.foldersIn(parent);
    const next = siblings[siblings.indexOf(id) + 1];
    if (next) return next;
    if (parent === null) return null;
    return this.items(parent)[0]?.row.id ?? this.#afterFolder(parent);
  }

  #previous(id: string, isOpen: (folder: string) => boolean): string | null {
    if (id === this.root) return null;
    const row = this.row(id)!;
    const siblings = this.foldersIn(row.parent);
    if (row.kind !== "folder") {
      const at = this.index(row);
      if (at > 0) return this.items(row.parent!)[at - 1].row.id;
    }
    const folder = row.kind === "folder" ? siblings[siblings.indexOf(id) - 1] : siblings[siblings.length - 1];
    return folder ? this.#lastIn(folder, isOpen) : (row.parent ?? this.root);
  }

  /** The last row shown in a folder; the folder itself if it is closed or empty. */
  #lastIn(id: string, isOpen: (folder: string) => boolean): string {
    if (!isOpen(id)) return id;
    const items = this.items(id);
    if (items.length) return items[items.length - 1].row.id;
    const folders = this.foldersIn(id);
    return folders.length ? this.#lastIn(folders[folders.length - 1], isOpen) : id;
  }

  #last(isOpen: (folder: string) => boolean): string | null {
    return this.tops.length ? this.#lastIn(this.tops[this.tops.length - 1], isOpen) : this.root;
  }

  // ── changes ──

  /**
   * Take over a change: `ids` are the change's `rows` (session.ts). Only what is loaded is
   * changed; the result says how, for whoever draws it.
   */
  update(ids: string[]): TreeEdits {
    const edits: TreeEdits = { folders: false, items: new Map() };
    if (!this.#source || ids.length === 0) return edits;
    const touched = new Set(ids);
    const found = new Map(parse(this.#source.treeAffected(ids)).map((r) => [r.id, r]));
    for (const id of touched) if (!found.has(id)) this.views.delete(id);
    for (const r of found.values()) if (r.kind === "view") this.views.set(r.id, r);
    if (ids.some((id) => this.#folders.has(id) || found.get(id)?.kind === "folder")) {
      edits.folders = true;
      this.#readFolders();
    }

    /** Per folder: rows that leave their place, rows that get one, and rows that only look different. */
    const work = new Map<string, { out: Entry[]; in: Entry[]; same: { old: Entry; entry: Entry }[] }>();
    const of = (folder: string) => {
      let w = work.get(folder);
      if (!w) work.set(folder, (w = { out: [], in: [], same: [] }));
      return w;
    };
    for (const id of new Set([...ids, ...found.keys()])) {
      const old = this.#loaded.get(id);
      const row = found.get(id);
      if (row?.kind === "folder") continue;
      const loaded = !!row && this.isLoaded(row.parent!);
      const entry = loaded ? this.#entry(row) : null;
      if (old && entry && !touched.has(id) && old.row.label === row!.label && old.row.parent === row!.parent) {
        of(row!.parent!).same.push({ old, entry });
      } else {
        if (old) of(old.row.parent!).out.push(old);
        if (entry) of(row!.parent!).in.push(entry);
      }
      if (entry) this.#loaded.set(id, entry);
      else this.#loaded.delete(id);
    }
    const position = this.#positions();
    for (const [folder, w] of work) {
      const list = this.#folders.get(folder)?.items;
      if (!list) continue;
      const out: ItemEdit[] = [];
      // One scan instead of one per row, if many rows look different.
      const at = w.same.length > 20 ? new Map(list.map((e, i) => [e, i])) : null;
      for (const { old, entry } of w.same) {
        const i = at ? at.get(old)! : list.indexOf(old);
        list[i] = entry;
        out.push({ type: "replace", at: i, row: entry.row });
      }
      const gone = w.out.map((e) => list.indexOf(e)).sort((a, b) => b - a);
      for (const i of gone) list.splice(i, 1);
      const places = w.in.map((entry) => {
        const i = this.#place(list, entry, position);
        list.splice(i, 0, entry);
        return { at: i, row: entry.row };
      });
      // A row that stays where it was is drawn again in place.
      if (gone.length === 1 && places.length === 1 && gone[0] === places[0].at) out.push({ type: "replace", ...places[0] });
      else {
        for (const i of gone) out.push({ type: "remove", at: i });
        for (const p of places) out.push({ type: "insert", ...p });
      }
      if (out.length) edits.items.set(folder, out);
    }
    return edits;
  }

  /** Where `entry` goes in a sorted list; equal labels go by their position in the model. */
  #place(list: Entry[], entry: Entry, position: (id: string) => number): number {
    let [lo, hi] = [0, list.length];
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      const order = this.collation.compareKeys(list[mid].key, entry.key) || position(list[mid].row.id) - position(entry.row.id);
      if (order < 0) lo = mid + 1;
      else hi = mid;
    }
    return lo;
  }

  /** Positions in the model now, each asked once. */
  #positions(): (id: string) => number {
    const known = new Map<string, number>();
    return (id) => {
      let at = known.get(id);
      if (at === undefined) known.set(id, (at = this.#source!.treePosition(id) ?? 0));
      return at;
    };
  }

  /** Read all folders again; loaded lists stay with their folders. */
  #readFolders() {
    const old = this.#folders;
    this.#folders = new Map();
    this.tops = [];
    this.total = 0;
    for (const row of parse(this.#source!.treeFolders())) {
      this.#folders.set(row.id, { row, key: this.collation.key(row.label), folders: [], items: old.get(row.id)?.items ?? null });
      if (row.parent === null) this.tops.push(row.id);
      else this.#folders.get(row.parent)!.folders.push(row.id);
      this.total += row.count;
    }
    this.total -= this.#folders.size - this.tops.length;
    // Top-level folders keep the model's order; the others are sorted (stable).
    const key = (id: string) => this.#folders.get(id)!.key;
    for (const f of this.#folders.values()) if (f.folders.length > 1) f.folders.sort((a, b) => this.collation.compareKeys(key(a), key(b)));
    for (const [id, f] of old) if (!this.#folders.has(id)) for (const e of f.items ?? []) if (this.#loaded.get(e.row.id) === e) this.#loaded.delete(e.row.id);
  }
}
