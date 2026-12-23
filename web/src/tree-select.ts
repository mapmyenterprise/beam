// Selection in the model tree (stories 93, 102). Archi's tree is multi-select (TreeModelViewer:
// SWT.MULTI): Ctrl+click toggles a row, Shift+click selects the range from the anchor, the arrow
// keys move through the visible rows (Shift extends). Every tree action takes the whole selection.
// Where the rows are is up to a `RowSource`, the model tree or the search results, whichever is
// shown: most rows of a large model are not in the page (story 54).

/** A tree row's id, kind (`model`, `folder`, `view` or a concept type) and whether it is a top-level folder or the model. */
export interface TreeRowInfo {
  id: string;
  kind: string;
  top: boolean;
}

/** The rows of the model tree or of the search results, in the page or not. */
export interface RowSource {
  /** What a row stands for; `null` if there is no such row. */
  info(id: string): TreeRowInfo | null;
  /** The rows shown (not hidden in a closed folder) from top to bottom. */
  visible(): string[];
  /** The rows shown from `a` to `b` (either order); `null` if one of them is not shown. */
  range(a: string, b: string): string[] | null;
  /** The row shown `delta` (1, -1) after `id`; the last or first one for `Infinity` and `-Infinity`. */
  neighbour(id: string | null, delta: number): string | null;
  /** The rows above `id`, nearest first: what is selected after `id` is deleted. */
  before(id: string): string[];
  /** The row's element, drawn now if it was not in the page; `null` if the row is not shown. */
  element(id: string): HTMLElement | null;
  /** Scroll a row into view. */
  reveal(id: string): void;
}

export class TreeSelection {
  private ids = new Set<string>();
  /** Where a Shift+click range starts. */
  private anchor: string | null = null;
  /** The row the keyboard is on (the last one clicked or stepped to). */
  lead: string | null = null;

  /**
   * `source()`: the rows shown, the tree's or the search results'. `existing`: which ids are rows of
   * the tree. `sidebar`: the element around both.
   */
  constructor(
    private readonly source: () => RowSource,
    private readonly existing: (ids: string[]) => Set<string>,
    private readonly sidebar: HTMLElement,
  ) {}

  get(): string[] {
    return [...this.ids];
  }

  has(id: string): boolean {
    return this.ids.has(id);
  }

  get size(): number {
    return this.ids.size;
  }

  /** Replace the selection; the lead and anchor go to `lead` (default: the last id). */
  set(ids: string[], lead = ids[ids.length - 1] ?? null) {
    this.ids = new Set(ids);
    this.lead = lead;
    this.anchor = lead;
    this.mark();
  }

  /** Ctrl+A: every visible row (the lead stays). */
  selectAll() {
    const lead = this.lead;
    const all = this.source().visible();
    this.ids = new Set(all);
    this.lead = lead && this.ids.has(lead) ? lead : (all[0] ?? null);
    this.mark();
  }

  /** Drop ids that are no longer in the model (after a delete or an undo). */
  prune() {
    this.ids = this.existing([...this.ids]);
    this.mark();
  }

  /**
   * A click on a row: Ctrl (Cmd) toggles it, Shift selects the visible rows from the anchor to it,
   * else it becomes the only selected row (SWT tree rules).
   */
  click(id: string, mods: { ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }) {
    if (mods.shiftKey && this.anchor) {
      const range = this.range(this.anchor, id);
      this.ids = new Set(mods.ctrlKey || mods.metaKey ? [...this.ids, ...range] : range);
      this.lead = id;
    } else if (mods.ctrlKey || mods.metaKey) {
      // The last selected row stays: something is always selected (and shown in the inspector).
      if (!this.has(id)) this.ids.add(id);
      else if (this.ids.size > 1) this.ids.delete(id);
      this.lead = id;
      this.anchor = id;
    } else {
      this.ids = new Set([id]);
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
    const next = this.source().neighbour(this.lead, delta);
    if (!next) return null;
    const range = extend && this.anchor ? this.source().range(this.anchor, next) : null;
    if (range) {
      this.ids = new Set(range);
      this.lead = next;
      this.mark();
    } else {
      this.set([next]);
    }
    this.reveal(next);
    return next;
  }

  /** What a row stands for; `null` if it is not a row of the shown container. */
  info(id: string): TreeRowInfo | null {
    return this.source().info(id);
  }

  /** The row element of `id` in the shown container. */
  element(id: string): HTMLElement | null {
    return this.source().element(id);
  }

  /** Scroll a row into view. */
  reveal(id: string) {
    this.source().reveal(id);
  }

  /**
   * The rows above `id`, nearest first. After a delete Archi selects the row before the first
   * deleted one (its previous sibling, else its folder): the nearest that is left.
   */
  rowsBefore(id: string): string[] {
    return this.source().before(id);
  }

  /** Visible rows from `a` to `b` (either order), as ids. */
  private range(a: string, b: string): string[] {
    return this.source().range(a, b) ?? [b];
  }

  /** Show the selection on `rows` (default: all in the page): a selected row gets `.selected`, the lead `.lead`. */
  mark(rows: Iterable<HTMLElement> = this.sidebar.querySelectorAll<HTMLElement>(".item[data-id], summary[data-id]")) {
    for (const e of rows) {
      const id = e.dataset.id!;
      e.classList.toggle("selected", this.ids.has(id));
      e.classList.toggle("lead", this.ids.size > 1 && id === this.lead);
    }
  }
}
