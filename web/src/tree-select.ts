// Selection in the model tree (stories 93, 102). Archi's tree is multi-select (TreeModelViewer:
// SWT.MULTI): Ctrl+click toggles a row, Shift+click selects the range from the anchor, the arrow
// keys move through the visible rows (Shift extends). Every tree action takes the whole selection.
// The rows are the `.item[data-id]` and `summary[data-id]` elements of the tree or of the search
// results, whichever is shown.

/** A tree row's id, kind and whether it is a top-level folder or the model. */
export interface TreeRow {
  id: string;
  kind: string;
  top: boolean;
}

/** Rows in document order that are not hidden in a closed folder. */
export function visibleRows(root: HTMLElement): HTMLElement[] {
  const shown = (el: HTMLElement) => {
    // A summary is shown when its folder's parent folders are open; an item when all folders above are.
    let d = (el.tagName === "SUMMARY" ? el.parentElement?.parentElement : el.parentElement)?.closest("details");
    for (; d; d = d.parentElement?.closest("details")) if (!d.open) return false;
    return true;
  };
  return [...root.querySelectorAll<HTMLElement>(".item[data-id], summary[data-id]")].filter(shown);
}

/** What a row stands for. */
export function rowInfo(row: HTMLElement): TreeRow {
  const kind = row.dataset.kind ?? (row.classList.contains("model") ? "model" : "folder");
  return { id: row.dataset.id!, kind, top: kind === "model" || !!row.dataset.top };
}

export class TreeSelection {
  private ids: string[] = [];
  /** Where a Shift+click range starts. */
  private anchor: string | null = null;
  /** The row the keyboard is on (the last one clicked or stepped to). */
  lead: string | null = null;

  /** `root()` is the shown container: the tree, or the search results while searching. */
  constructor(private readonly root: () => HTMLElement) {}

  get(): string[] {
    return [...this.ids];
  }

  has(id: string): boolean {
    return this.ids.includes(id);
  }

  get size(): number {
    return this.ids.length;
  }

  /** Replace the selection; the lead and anchor go to `lead` (default: the last id). */
  set(ids: string[], lead = ids[ids.length - 1] ?? null) {
    this.ids = [...new Set(ids)];
    this.lead = lead;
    this.anchor = lead;
    this.mark();
  }

  /** Ctrl+A: every visible row (the lead stays). */
  selectAll() {
    const lead = this.lead;
    this.ids = visibleRows(this.root()).map((r) => r.dataset.id!);
    this.lead = lead && this.ids.includes(lead) ? lead : (this.ids[0] ?? null);
    this.mark();
  }

  /** Drop ids that are no longer shown (after a delete or an undo). */
  prune() {
    const sidebar = this.root().closest("#sidebar") ?? this.root();
    const all = new Set([...sidebar.querySelectorAll<HTMLElement>(".item[data-id], summary[data-id]")].map((r) => r.dataset.id!));
    this.ids = this.ids.filter((id) => all.has(id));
    this.mark();
  }

  /**
   * A click on a row: Ctrl (Cmd) toggles it, Shift selects the visible rows from the anchor to it,
   * else it becomes the only selected row (SWT tree rules).
   */
  click(id: string, mods: { ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }) {
    if (mods.shiftKey && this.anchor) {
      const range = this.range(this.anchor, id);
      this.ids = mods.ctrlKey || mods.metaKey ? [...new Set([...this.ids, ...range])] : range;
      this.lead = id;
    } else if (mods.ctrlKey || mods.metaKey) {
      // The last selected row stays: something is always selected (and shown in the inspector).
      if (!this.has(id)) this.ids = [...this.ids, id];
      else if (this.ids.length > 1) this.ids = this.ids.filter((x) => x !== id);
      this.lead = id;
      this.anchor = id;
    } else {
      this.ids = [id];
      this.lead = id;
      this.anchor = id;
    }
    this.mark();
  }

  /**
   * Arrow keys: move the lead `delta` visible rows (Home/End: to the first/last). With `extend`
   * the range from the anchor is selected, else the new row alone. Returns the new lead.
   */
  step(delta: number, extend: boolean): string | null {
    const rows = visibleRows(this.root()).map((r) => r.dataset.id!);
    if (rows.length === 0) return null;
    const at = this.lead ? rows.indexOf(this.lead) : -1;
    const next = rows[Math.max(0, Math.min(rows.length - 1, at < 0 ? 0 : at + delta))];
    if (extend && this.anchor && rows.includes(this.anchor)) {
      this.ids = this.range(this.anchor, next);
      this.lead = next;
      this.mark();
    } else {
      this.set([next]);
    }
    this.reveal(next);
    return next;
  }

  /** The row element of `id` in the shown container. */
  row(id: string): HTMLElement | null {
    return this.root().querySelector<HTMLElement>(`.item[data-id="${CSS.escape(id)}"], summary[data-id="${CSS.escape(id)}"]`);
  }

  /** Scroll a row into view. */
  reveal(id: string) {
    this.row(id)?.scrollIntoView({ block: "nearest" });
  }

  /**
   * Ids of the visible rows above `id`, nearest first. After a delete Archi selects the row
   * before the first deleted one (its previous sibling, else its folder): the nearest that is left.
   */
  rowsBefore(id: string): string[] {
    const row = this.row(id);
    if (!row) return [];
    // A folder's row is its <details>; its siblings are the folders and items next to it.
    const node = row.tagName === "SUMMARY" ? row.parentElement! : row;
    const out: string[] = [];
    const idOf = (e: Element | null) => (e?.tagName === "DETAILS" ? e.querySelector(":scope > summary") : e)?.getAttribute("data-id");
    for (let e = node.previousElementSibling; e; e = e.previousElementSibling) {
      const sid = e.matches(".item, details") ? idOf(e) : null;
      if (sid) out.push(sid);
    }
    for (let d = node.parentElement?.closest("details"); d; d = d.parentElement?.closest("details")) {
      const sid = idOf(d);
      if (sid) out.push(sid);
    }
    const model = this.root().querySelector<HTMLElement>(".item.model");
    if (model?.dataset.id) out.push(model.dataset.id);
    return out;
  }

  /** Visible rows from `a` to `b` (either order), as ids. */
  private range(a: string, b: string): string[] {
    const rows = visibleRows(this.root()).map((r) => r.dataset.id!);
    const i = rows.indexOf(a);
    const j = rows.indexOf(b);
    if (i < 0 || j < 0) return [b];
    return rows.slice(Math.min(i, j), Math.max(i, j) + 1);
  }

  /** Show the selection: every row of a selected id gets `.selected`, the lead `.lead`. */
  mark() {
    const sidebar = this.root().closest("#sidebar") ?? this.root();
    const ids = new Set(this.ids);
    sidebar.querySelectorAll<HTMLElement>("[data-id]").forEach((e) => {
      const isRow = e.matches(".item, summary");
      e.classList.toggle("selected", isRow && ids.has(e.dataset.id!));
      e.classList.toggle("lead", isRow && ids.size > 1 && e.dataset.id === this.lead);
    });
  }
}
