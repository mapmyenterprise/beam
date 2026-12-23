// Long lists of rows in a scrolling container (story 54): the rows are drawn in chunks, and only
// the chunks near the part that is shown are in the page; the others are empty boxes of the same
// height, so the scroll bar is right. A short list is drawn completely, without boxes around the
// rows. Used by the model tree (one list per folder) and by the search results.

/** Rows per chunk. */
const CHUNK = 50;
/** Chunks that stay drawn after they were scrolled away, before the ones farthest off are emptied. */
const KEEP = 40;

interface Chunk {
  /** The box; `null` for a short list, whose rows are directly in the parent. */
  box: HTMLElement | null;
  count: number;
  drawn: boolean;
}

export interface RowList {
  /** The rows `from` to `to` (without `to`), as they are now. */
  make(from: number, to: number): HTMLElement[];
  /** The expected height of row `i` in pixels, before it is drawn. */
  height(i: number): number;
  /** Rows were put into the page. */
  drawn(rows: HTMLElement[]): void;
}

/** One list of rows at the end of `parent`. */
export class RowChunks {
  #chunks: Chunk[] = [];
  #count = 0;

  /** `whole`: draw all rows now. */
  constructor(
    private readonly parent: HTMLElement,
    private readonly rows: RowList,
    count: number,
    private readonly whole: boolean,
  ) {
    this.resize(count);
  }

  /** Start again with `count` rows (none of the drawn ones is kept). */
  resize(count: number) {
    for (const c of this.#chunks) c.box?.remove();
    if (this.whole) for (let i = 0; i < this.#count; i++) this.parent.lastElementChild!.remove();
    this.#chunks = [];
    this.#count = count;
    if (this.whole) {
      const all = this.rows.make(0, count);
      this.parent.append(...all);
      this.#chunks.push({ box: null, count, drawn: true });
      this.rows.drawn(all);
      return;
    }
    for (let from = 0; from < count; from += CHUNK) {
      const box = document.createElement("div");
      box.className = "row-chunk";
      const chunk = { box, count: Math.min(CHUNK, count - from), drawn: false };
      this.#chunks.push(chunk);
      this.#estimate(chunk, from);
    }
    this.parent.append(...this.#chunks.map((c) => c.box!));
  }

  get count(): number {
    return this.#count;
  }

  /** The element of row `i`; `draw`: put its chunk into the page if it is not there. */
  row(i: number, draw = false): HTMLElement | null {
    const at = this.#find(i);
    if (!at) return null;
    if (!at.chunk.drawn) {
      if (!draw) return null;
      this.#draw(at.chunk, at.from);
    }
    return this.#element(at.chunk, i - at.from);
  }

  /** A row was inserted at `i`; `make` gives it (called if its chunk is drawn). */
  insert(i: number, make: () => HTMLElement) {
    const at = this.#find(i) ?? this.#lastOrNew();
    const chunk = at.chunk;
    if (chunk.drawn) {
      const row = make();
      const container = chunk.box ?? this.parent;
      container.insertBefore(row, chunk.count > i - at.from ? this.#element(chunk, i - at.from) : null);
      chunk.count++;
      this.#count++;
      this.rows.drawn([row]);
      return;
    }
    chunk.count++;
    this.#count++;
    this.#estimate(chunk, at.from);
  }

  remove(i: number) {
    const at = this.#find(i);
    if (!at) return;
    if (at.chunk.drawn) this.#element(at.chunk, i - at.from)?.remove();
    at.chunk.count--;
    this.#count--;
    if (!at.chunk.drawn) this.#estimate(at.chunk, at.from);
    if (at.chunk.count === 0 && at.chunk.box) {
      at.chunk.box.remove();
      this.#chunks.splice(this.#chunks.indexOf(at.chunk), 1);
    }
  }

  replace(i: number, make: () => HTMLElement) {
    const old = this.row(i);
    if (!old) return;
    const row = make();
    old.replaceWith(row);
    this.rows.drawn([row]);
  }

  /** Draw the chunks between the page positions `top` and `bottom`; the ones drawn go to `seen`. */
  fill(top: number, bottom: number, seen: Set<Chunk>): boolean {
    if (this.whole || !this.#chunks.length) return false;
    // The boxes follow each other: find the first one that reaches below `top`.
    let [lo, hi] = [0, this.#chunks.length];
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (this.#chunks[mid].box!.getBoundingClientRect().bottom < top) lo = mid + 1;
      else hi = mid;
    }
    const near: Chunk[] = [];
    for (let i = lo; i < this.#chunks.length && this.#chunks[i].box!.getBoundingClientRect().top <= bottom; i++) near.push(this.#chunks[i]);
    let any = false;
    for (const chunk of near) {
      if (!chunk.drawn) {
        this.#draw(chunk, this.#from(chunk));
        any = true;
      }
      seen.add(chunk);
    }
    return any;
  }

  /** Empty the drawn chunks that are not among `seen`. */
  clear(seen: Set<Chunk>) {
    const far = this.#chunks.filter((c) => c.box && c.drawn && !seen.has(c));
    // Read every height before the first write: a read after a write lays the page out again.
    const heights = far.map((c) => c.box!.getBoundingClientRect().height);
    far.forEach((c, i) => {
      c.box!.replaceChildren();
      c.box!.style.height = `${heights[i]}px`;
      c.drawn = false;
    });
  }

  get drawnChunks(): number {
    return this.whole ? 0 : this.#chunks.filter((c) => c.drawn).length;
  }

  #element(chunk: Chunk, i: number): HTMLElement | null {
    if (chunk.box) return chunk.box.children[i] as HTMLElement;
    return this.parent.children[this.parent.childElementCount - this.#count + i] as HTMLElement;
  }

  #find(i: number): { chunk: Chunk; from: number } | null {
    let from = 0;
    for (const chunk of this.#chunks) {
      if (i < from + chunk.count) return { chunk, from };
      from += chunk.count;
    }
    return null;
  }

  #from(chunk: Chunk): number {
    let from = 0;
    for (const c of this.#chunks) {
      if (c === chunk) return from;
      from += c.count;
    }
    return from;
  }

  /** Where a row after the last one goes: into the last chunk, or a new one if that is full. */
  #lastOrNew(): { chunk: Chunk; from: number } {
    const last = this.#chunks[this.#chunks.length - 1];
    if (last && (!last.box || last.count < 2 * CHUNK)) return { chunk: last, from: this.#count - last.count };
    const box = document.createElement("div");
    box.className = "row-chunk";
    this.parent.append(box);
    const chunk = { box, count: 0, drawn: false };
    this.#chunks.push(chunk);
    return { chunk, from: this.#count };
  }

  #draw(chunk: Chunk, from: number) {
    const rows = this.rows.make(from, from + chunk.count);
    chunk.box!.style.height = "";
    chunk.box!.replaceChildren(...rows);
    chunk.drawn = true;
    this.rows.drawn(rows);
  }

  #estimate(chunk: Chunk, from: number) {
    let height = 0;
    for (let i = from; i < from + chunk.count; i++) height += this.rows.height(i);
    chunk.box!.style.height = `${height}px`;
  }
}

/**
 * Draw what `viewport` shows of `lists` and a page around it. `hold`: empty nothing now (a drag
 * from a row ends when the row leaves the page).
 */
export function fillViewport(viewport: HTMLElement, lists: () => RowChunks[], hold: boolean) {
  // Drawing can change heights a little: look again until nothing is missing.
  for (let round = 0; round < 5; round++) {
    const box = viewport.getBoundingClientRect();
    if (!box.height) return;
    const seen = new Set<Chunk>();
    const shown = lists();
    let any = false;
    for (const list of shown) any = list.fill(box.top - box.height, box.bottom + box.height, seen) || any;
    if (any) continue;
    if (!hold && shown.reduce((n, l) => n + l.drawnChunks, 0) > KEEP) for (const l of shown) l.clear(seen);
    return;
  }
}
