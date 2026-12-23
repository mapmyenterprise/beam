// The model tree in the page (story 54): nested <details> for the folders and one row per concept
// and view, as before, but a long folder (or any folder of a large model) is filled when it is
// first opened and draws only the rows near the part that is shown (row-chunks.ts). After a change
// only the folders and rows it concerns are drawn again. The rows themselves (icon, text, click,
// drag) are made by the workbench (main.ts); what the tree holds is in tree-data.ts.

import type { TreeRow } from "./generated/TreeRow";
import { fillViewport, RowChunks } from "./row-chunks";
import { TreeData, type TreeSource } from "./tree-data";
import type { Collation } from "./tree-model";
import type { RowSource, TreeRowInfo } from "./tree-select";

/** Folders with up to this many rows are drawn completely, unless the model is large. */
const WHOLE_FOLDER = 200;
/** Above this many concepts and views no folder is drawn completely. */
const LARGE_MODEL = 2000;
/** Larger folders stay closed when a model is opened. */
const OPEN_AT_FIRST = 1000;
/** A change to more rows than this reads the tree again instead of patching it. */
const PATCH_LIMIT = 500;

export interface ModelTreeHost {
  collation: Collation;
  /** The row of a concept or view. */
  itemRow(row: TreeRow): HTMLElement;
  /** Fill and wire a folder's <summary> (`text` is its text). */
  folderRow(summary: HTMLElement, row: TreeRow): void;
  /** Rows (or folders' rows) were put into the page: show what is marked on them. */
  drawn(rows: HTMLElement[]): void;
  /** A row is being dragged: keep it in the page. */
  dragging(): boolean;
}

/** A folder in the page. */
interface FolderEl {
  el: HTMLDetailsElement;
  summary: HTMLElement;
  /** Its concepts and views, once it was opened. */
  list: RowChunks | null;
}

const folderText = (row: TreeRow) => `${row.label} (${row.count})`;

export class ModelTree implements RowSource {
  readonly data: TreeData;
  #els = new Map<string, FolderEl>();
  /** Open folders that are not in the page (inside a folder that was not opened yet). */
  #open = new Set<string>();
  #head: HTMLElement[] = [];
  /** Heights of a row with and without an icon, measured once. */
  #heights: { icon: number; plain: number } | null = null;

  constructor(
    private readonly el: HTMLElement,
    private readonly host: ModelTreeHost,
  ) {
    this.data = new TreeData(host.collation);
    el.addEventListener("scroll", () => this.fill());
    // Also when the tree comes back after a search.
    new ResizeObserver(() => this.fill()).observe(el);
  }

  // ── content ──

  /** Show another model's tree: small folders open. */
  open(source: TreeSource, root: string) {
    this.data.open(source, root);
    this.#open.clear();
    const few = (row: TreeRow, siblings: number) => siblings < 12 && row.count <= OPEN_AT_FIRST;
    for (const id of this.data.branch(null)) {
      const row = this.data.row(id)!;
      if (few(row, row.parent ? this.data.row(row.parent)!.count : this.data.tops.length)) this.#open.add(id);
    }
    this.#els.clear();
    this.#build();
    this.el.scrollTop = 0;
  }

  /** Read everything again; the open folders stay open and the tree stays where it is scrolled. */
  reload(source: TreeSource, root: string) {
    this.#open = new Set(this.data.branch(null).filter(this.isOpen));
    const top = this.el.scrollTop;
    this.data.open(source, root);
    this.#els.clear();
    this.#build();
    this.el.scrollTop = top;
    this.fill();
  }

  /** Take over a change: `rows` as in `Change`; `texts`: label expressions may give another text. */
  update(source: TreeSource, root: string, rows: string[] | null, texts: boolean) {
    const expressions = texts && (this.data.expressions || source.treeHasExpressions());
    if (!rows || rows.length > PATCH_LIMIT || expressions || root !== this.data.root) {
      this.reload(source, root);
      return;
    }
    const edits = this.data.update(rows);
    for (const [folder, list] of edits.items) {
      const chunks = this.#els.get(folder)?.list;
      if (!chunks) continue;
      for (const e of list) {
        if (e.type === "remove") chunks.remove(e.at);
        else if (e.type === "insert") chunks.insert(e.at, () => this.host.itemRow(e.row));
        else chunks.replace(e.at, () => this.host.itemRow(e.row));
      }
    }
    if (edits.folders) this.#syncFolders(new Set(edits.items.keys()));
    if (edits.folders || edits.items.size) this.fill();
  }

  /** What stands above the folders: the model's row, the problems. */
  setHead(head: HTMLElement[]) {
    for (const e of this.#head) e.remove();
    this.#head = head;
    this.el.prepend(...head);
    this.host.drawn(head);
  }

  #build() {
    this.el.replaceChildren(...this.#head);
    for (const id of this.data.tops) this.el.append(this.#folder(id).el);
    // Filled when the folder is in the page: icons are measured there.
    for (const id of this.data.tops) this.#fillOpen(id);
    this.fill();
  }

  /** A folder's <details>, empty but for its <summary>. */
  #folder(id: string): FolderEl {
    const row = this.data.row(id)!;
    const el = document.createElement("details");
    el.dataset.id = id;
    el.open = this.#open.delete(id);
    const summary = document.createElement("summary");
    this.#label(summary, row);
    this.host.folderRow(summary, row);
    el.append(summary);
    const f: FolderEl = { el, summary, list: null };
    this.#els.set(id, f);
    el.addEventListener("toggle", () => {
      if (el.open && this.#els.get(id) === f) {
        this.#fillOpen(id);
        this.fill();
      }
    });
    this.host.drawn([summary]);
    return f;
  }

  #label(summary: HTMLElement, row: TreeRow) {
    const text = folderText(row);
    if (summary.textContent !== text) summary.textContent = text;
    summary.dataset.name = row.name;
    summary.dataset.id = row.id;
    summary.dataset.kind = "folder";
    summary.dataset.folderType = row.folder_type ?? "";
  }

  /** Is a folder drawn completely, all its rows at once? */
  #isWhole(id: string): boolean {
    return this.data.itemCount(id) <= WHOLE_FOLDER && this.data.total <= LARGE_MODEL;
  }

  /**
   * Put the content of a folder (and of the folders in it) into the page: of open folders, and of
   * the closed ones too in a small model, where it costs nothing and the browser's own search
   * finds the rows.
   */
  #fillOpen(id: string) {
    const f = this.#els.get(id);
    if (!f || f.list || !(f.el.open || this.#isWhole(id))) return;
    const folders = this.data.foldersIn(id);
    f.el.append(...folders.map((s) => this.#folder(s).el));
    f.list = this.#list(id, f.el);
    for (const s of folders) this.#fillOpen(s);
  }

  #list(id: string, parent: HTMLElement): RowChunks {
    const plain = ["relations", "diagrams"].includes(this.data.row(id)!.folder_type ?? "");
    const count = this.data.itemCount(id);
    return new RowChunks(
      parent,
      {
        make: (from, to) =>
          this.data
            .items(id)
            .slice(from, to)
            .map((e) => this.host.itemRow(e.row)),
        height: () => (plain ? this.#rowHeights().plain : this.#rowHeights().icon),
        drawn: (rows) => this.host.drawn(rows),
      },
      count,
      this.#isWhole(id),
    );
  }

  /** Folders came, went, moved or changed their text; `patched`: their lists are up to date. */
  #syncFolders(patched: Set<string>) {
    const drop = (id: string, f: FolderEl) => {
      if (f.el.open && this.data.isFolder(id)) this.#open.add(id);
      f.el.remove();
      this.#els.delete(id);
    };
    // Gone, or now in a folder whose content is not in the page.
    for (const [id, f] of [...this.#els]) if (!this.data.isFolder(id) || this.data.above(id).some((a) => !this.#els.get(a)?.list)) drop(id, f);
    const place = (parent: HTMLElement, folders: string[], after: Element | undefined) => {
      let last = after;
      for (const id of folders) {
        const el = (this.#els.get(id) ?? this.#folder(id)).el;
        const next = last ? last.nextElementSibling : parent.firstElementChild;
        if (next !== el) parent.insertBefore(el, next);
        last = el;
      }
    };
    place(this.el, this.data.tops, this.#head[this.#head.length - 1]);
    for (const id of this.data.branch(null)) {
      const f = this.#els.get(id);
      if (!f) continue;
      this.#label(f.summary, this.data.row(id)!);
      if (f.list) {
        place(f.el, this.data.foldersIn(id), f.summary);
        // A list that was never read only has its number of rows.
        const count = this.data.itemCount(id);
        if (!patched.has(id) && !this.data.isLoaded(id) && f.list.count !== count) f.list.resize(count);
      }
      this.#fillOpen(id);
    }
  }

  /** Draw the rows near the part of the tree that is shown. */
  fill() {
    fillViewport(this.el, () => this.#shownLists(), this.host.dragging());
  }

  #shownLists(): RowChunks[] {
    const out: RowChunks[] = [];
    const level = (folders: string[]) => {
      for (const id of folders) {
        const f = this.#els.get(id);
        if (!f?.el.open || !f.list) continue;
        level(this.data.foldersIn(id));
        out.push(f.list);
      }
    };
    level(this.data.tops);
    return out;
  }

  #rowHeights(): { icon: number; plain: number } {
    if (this.#heights) return this.#heights;
    const probe = document.createElement("div");
    probe.className = "item";
    probe.innerHTML = '<svg class="icon" width="20" height="20"></svg><span class="name">X</span>';
    this.el.append(probe);
    const icon = probe.getBoundingClientRect().height;
    probe.firstElementChild!.remove();
    const plain = probe.getBoundingClientRect().height;
    probe.remove();
    // Not measured while the tree is hidden (a search is shown): the usual heights.
    if (!icon) return { icon: 22, plain: 20 };
    return (this.#heights = { icon, plain });
  }

  // ── folders ──

  readonly isOpen = (folder: string): boolean => this.#els.get(folder)?.el.open ?? this.#open.has(folder);

  setOpen(folder: string, open: boolean) {
    this.#set([folder], open);
  }

  /** Open or close a folder and every folder below it (`null`: all). */
  setBranchOpen(folder: string | null, open: boolean) {
    this.#set(this.data.branch(folder), open);
  }

  /** `folders`: each one after the folder it is in. */
  #set(folders: string[], open: boolean) {
    for (const id of folders) {
      const f = this.#els.get(id);
      if (f) {
        f.el.open = open;
        this.#fillOpen(id);
      } else if (open) this.#open.add(id);
      else this.#open.delete(id);
    }
    this.fill();
  }

  /** Open the folders above these rows. */
  openTo(ids: string[]) {
    const parents = new Set(ids.length === 1 ? this.data.above(ids[0]) : this.data.rows(ids).flatMap((r) => (r.parent ? [r.parent] : [])));
    const above = new Set([...parents].flatMap((p) => [...this.data.above(p).reverse(), p]));
    // From the outside in, so that each one is in the page when it is opened.
    const closed = [...above].filter((f) => !this.isOpen(f));
    if (closed.length) this.#set(closed, true);
  }

  // ── rows for the selection, the keys and drag and drop ──

  info(id: string): TreeRowInfo | null {
    if (id === this.data.root) return { id, kind: "model", top: true };
    const row = this.data.row(id);
    return row && { id, kind: row.kind, top: row.top };
  }

  existing(ids: string[]): Set<string> {
    return this.data.existing(ids);
  }

  visible(): string[] {
    return this.data.visible(this.isOpen);
  }

  range(a: string, b: string): string[] | null {
    return this.data.range(a, b, this.isOpen);
  }

  neighbour(id: string | null, delta: number): string | null {
    return this.data.neighbour(id, delta, this.isOpen);
  }

  before(id: string): string[] {
    return this.data.before(id);
  }

  element(id: string): HTMLElement | null {
    const found = this.el.querySelector<HTMLElement>(`.item[data-id="${CSS.escape(id)}"], summary[data-id="${CSS.escape(id)}"]`);
    if (found) return found;
    const row = this.data.row(id);
    if (!row?.parent || row.kind === "folder" || !this.data.above(id).every(this.isOpen)) return null;
    return this.#els.get(row.parent)?.list?.row(this.data.index(row), true) ?? null;
  }

  reveal(id: string) {
    this.element(id)?.scrollIntoView({ block: "nearest" });
    this.fill();
    // The rows drawn around it can move it a little.
    this.element(id)?.scrollIntoView({ block: "nearest" });
  }
}
