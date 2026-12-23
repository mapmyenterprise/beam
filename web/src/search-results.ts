// The search results in the sidebar: a list of rows, of which only those near the shown part are in
// the page (row-chunks.ts), so that a search with 50,000 hits does not stop it (story 54). The
// head says how many there are.

import { label } from "./palette";
import { fillViewport, RowChunks } from "./row-chunks";
import type { RowSource, TreeRowInfo } from "./tree-select";

/** One hit of the core's `search`. */
export interface Hit {
  id: string;
  name: string;
  kind: string;
  matched: "" | "name" | "documentation" | "property";
  detail: string;
}

/** Up to this many hits are drawn at once. */
const WHOLE_LIST = 200;

export interface SearchResultsHost {
  itemRow(hit: Hit): HTMLElement;
  /** Rows were put into the page: show what is marked on them. */
  drawn(rows: HTMLElement[]): void;
  /** A row is being dragged: keep it in the page. */
  dragging(): boolean;
}

export class SearchResults implements RowSource {
  #hits: Hit[] = [];
  #at = new Map<string, number>();
  #list: RowChunks | null = null;

  constructor(
    private readonly el: HTMLElement,
    private readonly host: SearchResultsHost,
  ) {
    el.addEventListener("scroll", () => this.#fill());
    new ResizeObserver(() => this.#fill()).observe(el);
  }

  /** Show these hits; `null`: no search is active. */
  show(hits: Hit[] | null) {
    this.#hits = hits ?? [];
    this.#at = new Map(this.#hits.map((h, i) => [h.id, i]));
    this.#list = null;
    this.el.replaceChildren();
    if (!hits) return;
    const head = document.createElement("div");
    head.className = "results-head";
    head.textContent = `${hits.length} result${hits.length === 1 ? "" : "s"}`;
    this.el.append(head);
    this.#list = new RowChunks(
      this.el,
      {
        make: (from, to) => hits.slice(from, to).map((h) => this.#row(h)),
        // A guess; a drawn row has its own height.
        height: (i) => (hits[i].detail ? 40 : 22),
        drawn: (rows) => this.host.drawn(rows),
      },
      hits.length,
      hits.length <= WHOLE_LIST,
    );
    this.#fill();
  }

  #row(hit: Hit): HTMLElement {
    const row = this.host.itemRow(hit);
    const small = (className: string, text: string) => row.appendChild(Object.assign(document.createElement("small"), { className, textContent: text }));
    small("kind", hit.kind === "view" ? "View" : label(hit.kind));
    if (hit.detail) small("detail", hit.detail);
    return row;
  }

  #fill() {
    const list = this.#list;
    if (list) fillViewport(this.el, () => [list], this.host.dragging());
  }

  // ── rows for the selection and the keys ──

  info(id: string): TreeRowInfo | null {
    const at = this.#at.get(id);
    return at === undefined ? null : { id, kind: this.#hits[at].kind, top: false };
  }

  visible(): string[] {
    return this.#hits.map((h) => h.id);
  }

  range(a: string, b: string): string[] | null {
    const [i, j] = [this.#at.get(a), this.#at.get(b)];
    if (i === undefined || j === undefined) return null;
    return this.#hits.slice(Math.min(i, j), Math.max(i, j) + 1).map((h) => h.id);
  }

  neighbour(id: string | null, delta: number): string | null {
    const at = id === null ? undefined : this.#at.get(id);
    const next = at === undefined ? 0 : at + delta;
    return this.#hits[Math.max(0, Math.min(this.#hits.length - 1, next))]?.id ?? null;
  }

  before(id: string): string[] {
    return this.#hits
      .slice(0, this.#at.get(id) ?? 0)
      .map((h) => h.id)
      .reverse();
  }

  element(id: string): HTMLElement | null {
    const at = this.#at.get(id);
    return at === undefined ? null : (this.#list?.row(at, true) ?? null);
  }

  reveal(id: string) {
    this.element(id)?.scrollIntoView({ block: "nearest" });
    this.#fill();
    // The rows drawn around it can move it a little.
    this.element(id)?.scrollIntoView({ block: "nearest" });
  }
}
