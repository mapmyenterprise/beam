// A release to look at (story 56): its views, a search over everything in it, and what is known about
// the object that was clicked. A dialog over the workbench with a model of its own: nothing in it can
// be edited, and the open model stays as it is. Every text of the model becomes a text node.

import { h, nameOr, typeName } from "./change-texts";
import { dialog } from "./exchange";
import { contentBounds } from "./export-image";
import type { Inspection } from "./generated/Inspection";
import type { Ref } from "./generated/Ref";
import type { TreeRow } from "./generated/TreeRow";
import { lang, t } from "./i18n";
import { elementIcon, fitIcons } from "./palette";
import type { ArchiModel } from "./pkg/archimate";
import { renderSvg, type RenderView } from "./render";
import { SearchResults, type Hit } from "./search-results";
import { imageUrls } from "./session";

const EDGE = 16;
const ZOOMS = [0.25, 0.5, 0.75, 1, 1.5, 2, 3, 4];

/** Show `model` until the dialog is closed; the caller frees it. `subtitle`: status and date. */
export async function showRelease(model: ArchiModel, title: string, subtitle: string): Promise<void> {
  const images = imageUrls(model);
  const views: Hit[] = (JSON.parse(model.treeViews()) as TreeRow[])
    .map((v) => ({ id: v.id, name: v.name, kind: "view", matched: "" as const, detail: "" }))
    .sort((a, b) => a.name.localeCompare(b.name, lang));
  let view: RenderView | null = null;
  /** The figure or connection picked on the view. */
  let picked: string | null = null;
  let zoom = 1;

  // ── the list: all views, or what the search finds ──

  const search = h("input", { type: "search", placeholder: t("Search this release…"), ariaLabel: t("Search this release…") });
  const listEl = h("div", { className: "rel-list" });
  const list = new SearchResults(listEl, {
    itemRow: (hit) => {
      const isView = hit.kind === "view";
      const row = h("div", { className: isView ? "item view" : "item", tabIndex: 0 });
      row.dataset.id = hit.id;
      row.setAttribute("role", "button");
      const icon = !isView && !hit.kind.endsWith("Relationship");
      row.append(...(icon ? [elementIcon(hit.kind)] : []), h("span", { className: "name" }, nameOr(hit.name, hit.kind)));
      row.classList.toggle("selected", isView && hit.id === view?.id);
      const go = () => (isView ? showView(hit.id) : inspect(hit.id));
      row.addEventListener("click", go);
      row.addEventListener("keydown", (ev) => {
        if (ev.key !== "Enter" && ev.key !== " ") return;
        ev.preventDefault();
        go();
      });
      return row;
    },
    drawn: (drawn) => fitIcons(...drawn),
    dragging: () => false,
  });
  function drawList() {
    const text = search.value;
    if (!text.trim()) return list.show(views);
    const query = { text, in_name: true, in_documentation: true, in_properties: true, property_key: null, scope: "all" };
    list.show(JSON.parse(model.search(query)) as Hit[]);
  }
  let timer = 0;
  search.addEventListener("input", () => {
    clearTimeout(timer);
    timer = window.setTimeout(drawList, 150);
  });
  // Enter would press the dialog's button.
  search.addEventListener("keydown", (ev) => ev.key === "Enter" && ev.preventDefault());

  // ── the view ──

  const canvas = h("div", { className: "rel-canvas", tabIndex: 0 });
  canvas.setAttribute("role", "region");
  canvas.setAttribute("aria-label", t("View"));
  const name = h("strong", { className: "rel-view-name" });
  const level = h("button", { type: "button", title: t("Fit to window") });
  const zoomButton = (text: string, label: string, by: number) => {
    const b = h("button", { type: "button", textContent: text, title: label, ariaLabel: label });
    b.addEventListener("click", () => step(by));
    return b;
  };
  level.addEventListener("click", () => {
    const b = view && contentBounds(view);
    if (!b) return;
    setZoom(Math.max(0.05, Math.min(1, canvas.clientWidth / (b.width + 2 * EDGE), canvas.clientHeight / (b.height + 2 * EDGE))));
  });
  canvas.addEventListener("click", (ev) => {
    const id = (ev.target as Element).closest<SVGElement>("[data-id]")?.dataset.id ?? null;
    picked = id;
    draw();
    const concept = view?.nodes.find((n) => n.id === id)?.element_id ?? view?.connections.find((c) => c.id === id)?.relationship_id;
    if (id) inspect(concept ?? id);
    else if (view) inspect(view.id);
  });

  function setZoom(to: number) {
    zoom = to;
    draw();
  }

  function step(by: number) {
    const next = by > 0 ? ZOOMS.find((z) => z > zoom + 0.001) : ZOOMS.filter((z) => z < zoom - 0.001).pop();
    if (next) setZoom(next);
  }

  function showView(id: string) {
    try {
      view = model.renderView(id) as RenderView;
    } catch {
      return;
    }
    picked = null;
    zoom = 1;
    draw();
    canvas.scrollTo(0, 0);
    for (const row of listEl.querySelectorAll<HTMLElement>(".item")) row.classList.toggle("selected", row.dataset.id === id);
    inspect(id);
  }

  function draw() {
    level.textContent = `${Math.round(zoom * 100)}%`;
    if (!view) {
      canvas.replaceChildren(h("p", { className: "hint" }, t("This release has no views.")));
      return;
    }
    name.textContent = view.name || t("(unnamed view)");
    const at = { left: canvas.scrollLeft, top: canvas.scrollTop };
    const svg = renderSvg(view, {
      imageUrl: (path) => images.get(path),
      selected: new Set(picked ? [picked] : []),
      scale: zoom,
      minWidth: (canvas.clientWidth - 4) / zoom,
      minHeight: (canvas.clientHeight - 4) / zoom,
      ids: "release-",
    });
    svg.setAttribute("role", "img");
    svg.setAttribute("aria-label", view.name || t("(unnamed view)"));
    canvas.replaceChildren(svg);
    canvas.scrollTo(at);
  }

  // ── what is known about an object ──

  const details = h("div", { className: "rel-details", tabIndex: 0 });

  function inspect(id: string) {
    let info: Inspection;
    try {
      info = model.inspect(id) as Inspection;
    } catch {
      return details.replaceChildren();
    }
    const rows: [string, Node | string][] = [];
    const say = (what: string, text: string | null) => text && rows.push([what, text]);
    if (info.source && info.target) say(t("Connects"), `${refName(info.source)} → ${refName(info.target)}`);
    say(t("Text"), info.text);
    say(t("Purpose"), info.purpose);
    say(t("Documentation"), info.documentation);
    for (const p of info.properties) rows.push([p.key || t("(no key)"), p.value ?? ""]);
    if (info.views.length) rows.push([t("Views"), h("span", { className: "rel-refs" }, ...info.views.slice(0, 50).map(viewLink))]);
    details.replaceChildren(
      h(
        "div",
        { className: "rel-object" },
        h("strong", {}, nameOr(info.name, info.kind)),
        h("span", { className: "muted" }, ` ${typeName(info.kind === "view" ? "View" : info.kind)}`),
      ),
      h("dl", {}, ...rows.flatMap(([what, text]) => [h("dt", {}, what), h("dd", {}, text)])),
    );
    details.scrollTo(0, 0);
  }

  const refName = (r: Ref) => nameOr(r.name, r.kind);

  function viewLink(ref: Ref) {
    const b = h("button", { type: "button", className: "link" }, ref.name || t("(unnamed view)"));
    b.addEventListener("click", () => showView(ref.id));
    return b;
  }

  // ── the dialog ──

  const bar = h("div", { className: "rel-bar" }, name, zoomButton("−", t("Zoom out"), -1), level, zoomButton("+", t("Zoom in"), 1));
  const body = h(
    "div",
    { className: "rel-viewer" },
    h("div", { className: "rel-side" }, search, listEl),
    h("div", { className: "rel-main" }, bar, canvas, details),
  );
  // The drawing fills its place, which has a size once the dialog is open.
  const sized = new ResizeObserver(() => draw());
  sized.observe(canvas);
  drawList();
  if (views[0]) showView(views[0].id);
  try {
    await dialog(title, [h("p", { className: "rel-about" }, subtitle), body], [{ label: t("Close"), value: "close", primary: true }], "release-viewer");
  } finally {
    clearTimeout(timer);
    sized.disconnect();
    for (const url of images.values()) URL.revokeObjectURL(url);
  }
}
