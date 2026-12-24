// The views of a comparison side by side (story 59): one view as it was before and as it is now, each
// drawn from its own model by the renderer of the canvas, with what differs marked by a frame and a
// sign. To look at only. Both sides scroll and zoom together. A tab of the editor area.

import { contentBounds } from "./export-image";
import { CHANGES, keyOf, marksOf, SIGNS } from "./compare-rows";
import type { Comparison } from "./generated/Comparison";
import type { ObjectChange } from "./generated/ObjectChange";
import type { ObjectChangeKind } from "./generated/ObjectChangeKind";
import { t } from "./i18n";
import type { ArchiModel } from "./pkg/archimate";
import { renderSvg, type RenderView } from "./render";

export interface ViewSide {
  model: ArchiModel;
  imageUrl(path: string): string | undefined;
}

export interface CompareViewsHost {
  result(): Comparison | null;
  /** The model of the state before, or of now. */
  side(before: boolean): ViewSide | null;
  /** What that model is called. */
  label(before: boolean): string;
  outdated(): boolean;
  describe(change: ObjectChange): string;
  /** A marked figure was clicked: select its change (`keyOf`). */
  pick(key: string): void;
}

const SVG_NS = "http://www.w3.org/2000/svg";
/** Room around the figures for the signs. */
const EDGE = 16;
const ZOOMS = [0.25, 0.5, 0.75, 1, 1.5, 2, 3, 4];
const WORDS: Record<ObjectChangeKind, string> = { added: t("added"), removed: t("removed"), changed: t("changed"), moved: t("moved") };

function h<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...children: (Node | string)[]) {
  const e = document.createElement(tag);
  Object.assign(e, props);
  e.append(...children);
  return e;
}

function s<K extends keyof SVGElementTagNameMap>(tag: K, attrs: Record<string, string | number>, ...children: (Node | string)[]) {
  const e = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
  e.append(...children);
  return e;
}

interface PaneOf {
  before: boolean;
  caption: HTMLElement;
  scroller: HTMLElement;
  view: RenderView | null;
}

export class CompareViews {
  #view: string | null = null;
  #focus: string | null = null;
  #zoom = 1;
  readonly #choice = h("select", { title: t("Views that differ") });
  readonly #level = h("button", { type: "button", title: t("Fit to window") });
  readonly #note = h("span", { className: "cmpv-note" });
  readonly #panes: PaneOf[];

  constructor(
    private readonly root: HTMLElement,
    private readonly host: CompareViewsHost,
  ) {
    this.#choice.setAttribute("aria-label", t("Views that differ"));
    this.#choice.addEventListener("change", () => this.show(this.#choice.value, null));
    const zoom = (text: string, name: string, run: () => void) => {
      const b = h("button", { type: "button", textContent: text, title: name, ariaLabel: name });
      b.addEventListener("click", run);
      return b;
    };
    this.#level.addEventListener("click", () => this.#fit());
    this.#level.dataset.action = "fit";
    const legend = h("span", { className: "cmpv-legend" });
    for (const c of CHANGES) legend.append(h("span", {}, h("span", { className: `cmp-sign ${c}` }, SIGNS[c]), ` ${WORDS[c]}`));
    legend.append(
      h(
        "span",
        { title: t("The figure is the same; the element or relationship it shows differs") },
        h("span", { className: "cmpv-concept" }),
        ` ${t("its concept changed")}`,
      ),
    );
    const bar = h(
      "div",
      { className: "toolbar cmpv-bar" },
      this.#choice,
      zoom("−", t("Zoom out"), () => this.#step(-1)),
      this.#level,
      zoom("+", t("Zoom in"), () => this.#step(1)),
      legend,
      this.#note,
    );
    this.#panes = [true, false].map((before) => {
      const scroller = h("div", { className: "cmpv-scroll", tabIndex: 0 });
      return { before, caption: h("div", { className: "cmpv-caption" }), scroller, view: null };
    });
    for (const p of this.#panes) {
      p.scroller.dataset.side = p.before ? "before" : "now";
      p.scroller.setAttribute("role", "region");
      const twin = this.#panes.find((x) => x !== p)!;
      p.scroller.addEventListener("scroll", () => {
        // The twin's own event finds both equal and ends it.
        if (twin.scroller.scrollLeft !== p.scroller.scrollLeft) twin.scroller.scrollLeft = p.scroller.scrollLeft;
        if (twin.scroller.scrollTop !== p.scroller.scrollTop) twin.scroller.scrollTop = p.scroller.scrollTop;
      });
      p.scroller.addEventListener("click", (ev) => {
        const id = (ev.target as Element).closest<SVGElement>("[data-id]")?.dataset.id;
        const key = id && this.#keyAt(id, p);
        if (key) this.host.pick(key);
      });
      p.scroller.addEventListener(
        "wheel",
        (ev) => {
          if (!ev.ctrlKey && !ev.metaKey) return;
          ev.preventDefault();
          this.#step(ev.deltaY < 0 ? 1 : -1);
        },
        { passive: false },
      );
    }
    root.replaceChildren(bar, h("div", { className: "cmpv-panes" }, ...this.#panes.map((p) => h("div", { className: "cmpv-pane" }, p.caption, p.scroller))));
    // The drawing fills its pane: another size needs another one.
    new ResizeObserver(() => this.#shown() && this.#draw(false)).observe(root);
  }

  /** Show a view, with one of its figures or connections picked out. */
  show(view: string, focus: string | null) {
    const other = view !== this.#view;
    this.#view = view;
    this.#focus = focus;
    if (other) this.#zoom = 1;
    if (!this.#shown()) return;
    this.#draw(true);
    if (other && !focus) for (const p of this.#panes) p.scroller.scrollTo(0, 0);
    if (focus) this.#reveal();
  }

  /** The comparison is another one, or out of date. */
  refresh() {
    const views = this.host.result()?.views ?? [];
    if (!views.some((v) => v.id === this.#view)) {
      this.#view = views[0]?.id ?? null;
      this.#focus = null;
    }
    if (this.#shown()) this.#draw(true);
  }

  /** Zoom keys while the tab has the focus. */
  key(ev: KeyboardEvent): boolean {
    if (!(ev.ctrlKey || ev.metaKey)) return false;
    if (ev.key === "=" || ev.key === "+") this.#step(1);
    else if (ev.key === "-") this.#step(-1);
    else if (ev.key === "0") this.#setZoom(1);
    else return false;
    return true;
  }

  #shown() {
    return this.root.offsetParent !== null;
  }

  /** The change behind a figure: its own, else that of the concept it shows. */
  #keyAt(id: string, p: PaneOf): string | null {
    const c = this.host.result();
    if (!c || !this.#view) return null;
    const { own, concepts } = marksOf(c, this.#view);
    const concept = p.view?.nodes.find((n) => n.id === id)?.element_id ?? p.view?.connections.find((x) => x.id === id)?.relationship_id;
    const change = own.get(id) ?? (concept ? concepts.get(concept) : undefined);
    return change ? keyOf(change) : null;
  }

  /** `read`: get the views from the models again; else only draw them (another zoom or size). */
  #draw(read: boolean) {
    const result = this.host.result();
    this.#choice.replaceChildren(...(result?.views ?? []).map((v) => new Option(v.name || t("(unnamed view)"), v.id, false, v.id === this.#view)));
    this.#choice.disabled = !result?.views.length;
    this.#level.textContent = `${Math.round(this.#zoom * 100)}%`;
    this.#note.textContent = this.host.outdated() ? t("The model has changed since; this comparison may be out of date.") : "";
    const shown = result?.views.find((v) => v.id === this.#view);
    if (read) {
      for (const p of this.#panes) {
        p.view = null;
        const side = this.host.side(p.before);
        if (!side || !this.#view) continue;
        try {
          p.view = side.model.renderView(this.#view) as RenderView;
        } catch {
          // The view is not in this state.
        }
      }
    }
    // Both drawings are as large as the larger one, so that they can scroll together.
    const bounds = this.#panes.map((p) => p.view && contentBounds(p.view)).filter((b) => !!b);
    const [x, y] = [Math.min(0, ...bounds.map((b) => b.x)) - EDGE, Math.min(0, ...bounds.map((b) => b.y)) - EDGE];
    const { clientWidth, clientHeight } = this.#panes[0].scroller;
    const width = Math.max((clientWidth - 4) / this.#zoom, ...bounds.map((b) => b.x + b.width + EDGE - x));
    const height = Math.max((clientHeight - 4) / this.#zoom, ...bounds.map((b) => b.y + b.height + EDGE - y));
    const marks = result && this.#view ? marksOf(result, this.#view) : null;
    for (const p of this.#panes) {
      const at = { left: p.scroller.scrollLeft, top: p.scroller.scrollTop };
      const label = this.host.label(p.before);
      p.caption.replaceChildren(h("strong", {}, p.before ? t("Before:") : t("Now:")), ` ${label}`);
      p.scroller.setAttribute("aria-label", p.before ? t("The view before") : t("The view now"));
      if (!p.view) {
        const text = !shown ? t("No view differs.") : p.before ? t("The view did not exist before.") : t("The view does not exist any more.");
        p.scroller.replaceChildren(h("p", { className: "hint" }, text));
        continue;
      }
      const svg = renderSvg(p.view, {
        imageUrl: (path) => this.host.side(p.before)?.imageUrl(path),
        scale: this.#zoom,
        ids: p.before ? "before-" : "now-",
      });
      // The renderer keeps room around the figures; both sides must have the same.
      svg.setAttribute("viewBox", `${x} ${y} ${width} ${height}`);
      svg.setAttribute("width", String(width * this.#zoom));
      svg.setAttribute("height", String(height * this.#zoom));
      svg.setAttribute("role", "img");
      svg.setAttribute("aria-label", p.view.name || t("(unnamed view)"));
      if (marks) this.#mark(svg, p.view, marks);
      p.scroller.replaceChildren(svg);
      p.scroller.scrollTo(at);
    }
  }

  /** Frames and signs over the figures and connections that differ. */
  #mark(svg: SVGSVGElement, view: RenderView, { own, concepts }: ReturnType<typeof marksOf>) {
    const layer = s("g", { class: "cmp-marks" });
    const sign = (c: ObjectChange, x: number, y: number) =>
      s(
        "g",
        { class: `cmp-tag ${c.change}`, "data-id": c.id },
        s("rect", { x, y, width: 16, height: 16, rx: 3 }),
        s("text", { x: x + 8, y: y + 13 }, SIGNS[c.change]),
      );
    const title = (c: ObjectChange) => s("title", {}, this.host.describe(c));
    for (const n of view.nodes) {
      const c = own.get(n.id);
      const concept = n.element_id ? concepts.get(n.element_id) : undefined;
      const change = c ?? concept;
      if (!change) continue;
      const box = { x: n.x - 4, y: n.y - 4, width: n.width + 8, height: n.height + 8, rx: 3 };
      const focus = n.id === this.#focus ? " focus" : "";
      layer.append(s("rect", { ...box, class: `cmp-frame ${c ? c.change : "concept"}${focus}`, "data-id": n.id }, title(change)));
      if (c) layer.append(sign(c, n.x - 12, n.y - 12));
    }
    for (const line of view.connections) {
      const c = own.get(line.id);
      const concept = line.relationship_id ? concepts.get(line.relationship_id) : undefined;
      const change = c ?? concept;
      if (!change) continue;
      const focus = line.id === this.#focus ? " focus" : "";
      const points = line.points.map((p) => p.join(",")).join(" ");
      layer.append(s("polyline", { points, class: `cmp-line ${c ? c.change : "concept"}${focus}`, "data-id": line.id }, title(change)));
      if (c) {
        // In the middle of the middle segment.
        const i = Math.max(1, Math.floor(line.points.length / 2));
        const [a, b] = [line.points[i - 1], line.points[i] ?? line.points[i - 1]];
        layer.append(sign(c, (a[0] + b[0]) / 2 - 8, (a[1] + b[1]) / 2 - 8));
      }
    }
    svg.append(layer);
  }

  #reveal() {
    for (const p of this.#panes) {
      const frame = [...p.scroller.querySelectorAll<SVGElement>(".cmp-frame, .cmp-line")].find((e) => e.dataset.id === this.#focus);
      if (!frame) continue;
      const [a, b] = [frame.getBoundingClientRect(), p.scroller.getBoundingClientRect()];
      if (a.top < b.top || a.left < b.left || a.bottom > b.bottom || a.right > b.right) {
        p.scroller.scrollLeft += a.left - b.left - Math.max(0, (b.width - a.width) / 2);
        p.scroller.scrollTop += a.top - b.top - Math.max(0, (b.height - a.height) / 2);
      }
      return;
    }
  }

  #step(by: 1 | -1) {
    const next = by > 0 ? ZOOMS.find((z) => z > this.#zoom + 0.001) : [...ZOOMS].reverse().find((z) => z < this.#zoom - 0.001);
    if (next) this.#setZoom(next);
  }

  /** Everything on both sides in the window, not larger than it is. */
  #fit() {
    const boxes = this.#panes.map((p) => p.view && contentBounds(p.view)).filter((b) => !!b);
    if (!boxes.length) return;
    const right = Math.max(...boxes.map((b) => b.x + b.width)) - Math.min(0, ...boxes.map((b) => b.x)) + 2 * EDGE + 4;
    const bottom = Math.max(...boxes.map((b) => b.y + b.height)) - Math.min(0, ...boxes.map((b) => b.y)) + 2 * EDGE + 4;
    const { clientWidth, clientHeight } = this.#panes[0].scroller;
    this.#setZoom(Math.max(0.1, Math.min(1, clientWidth / right, clientHeight / bottom)));
  }

  /** The middle of what is shown stays in the middle. */
  #setZoom(zoom: number) {
    const { scroller } = this.#panes[0];
    const by = zoom / this.#zoom;
    const middle = { x: scroller.scrollLeft + scroller.clientWidth / 2, y: scroller.scrollTop + scroller.clientHeight / 2 };
    this.#zoom = zoom;
    this.#draw(false);
    for (const p of this.#panes) p.scroller.scrollTo(middle.x * by - scroller.clientWidth / 2, middle.y * by - scroller.clientHeight / 2);
  }
}
